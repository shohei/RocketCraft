//! Import of OpenRocket `.ork` designs (zip, gzip or plain XML).
use crate::curve::ThrustCurve;
use crate::model::*;
use crate::sim::Conditions;
use roxmltree::Node;
use std::collections::BTreeMap;
use std::io::Read;

/// A simulation stored in the file, with the results OpenRocket saved for it.
#[derive(Clone, Debug)]
pub struct StoredSim {
    pub name: String,
    pub config: ConfigId,
    pub conditions: Conditions,
    /// OpenRocket plug-ins the simulation relied on. RocketCraft does not run them.
    pub extensions: Vec<String>,
    pub apogee: Option<f64>,
    pub max_velocity: Option<f64>,
    pub time_to_apogee: Option<f64>,
    pub flight_time: Option<f64>,
    pub landing_velocity: Option<f64>,
    pub rod_velocity: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Import {
    pub rocket: Rocket,
    pub sims: Vec<StoredSim>,
    /// Features of the design that RocketCraft does not model.
    pub notes: Vec<String>,
}

/// Generous bound that still stops a decompression bomb.
const MAX_XML: u64 = 512 << 20;

fn read_capped(r: impl Read) -> Result<String, String> {
    let mut s = String::new();
    r.take(MAX_XML + 1).read_to_string(&mut s).map_err(|e| format!("Cannot read the design: {e}"))?;
    if s.len() as u64 > MAX_XML { Err("The design file is too large".into()) } else { Ok(s) }
}

pub fn load(bytes: &[u8]) -> Result<Import, String> {
    let mut curves = BTreeMap::new();
    let xml = if bytes.starts_with(b"PK") {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| format!("Damaged .ork file: {e}"))?;
        let names: Vec<String> = zip.file_names().map(String::from).collect();
        let mut xml = None;
        for n in &names {
            let curve = n.strip_prefix("thrustcurves/").and_then(|k| k.strip_suffix(".rse"));
            if !n.ends_with(".ork") && curve.is_none() {
                continue;
            }
            let content = read_capped(zip.by_name(n).map_err(|e| format!("Damaged .ork file: {e}"))?)?;
            if n.ends_with(".ork") {
                xml = Some(content);
            } else if let Some(key) = curve {
                if let Ok(mut list) = ThrustCurve::parse_rse(&content) {
                    curves.insert(key.to_string(), list.remove(0));
                }
            }
        }
        xml.ok_or("The archive contains no rocket design")?
    } else if bytes.starts_with(&[0x1f, 0x8b]) {
        read_capped(flate2::read::GzDecoder::new(bytes))?
    } else {
        read_capped(bytes)?
    };
    parse(&xml, curves)
}

fn child<'a>(n: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    n.children().find(|c| c.has_tag_name(name))
}
fn text<'a>(n: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    child(n, name)?.text().map(str::trim)
}
fn num(n: Node, name: &str) -> Option<f64> {
    text(n, name)?.parse().ok().filter(|v: &f64| v.is_finite())
}
fn get(n: Node, name: &str) -> f64 {
    num(n, name).unwrap_or(0.0)
}
fn flag(n: Node, name: &str) -> bool {
    text(n, name) == Some("true")
}
/// `auto`, or a plain number.
fn auto(n: Node, name: &str) -> Auto {
    let t = text(n, name)?;
    if t.starts_with("auto") { None } else { t.parse().ok() }
}
/// Like [`auto`], but falls back to the size OpenRocket cached after the word `auto`.
fn cached(n: Node, name: &str) -> f64 {
    text(n, name).and_then(|t| t.trim_start_matches("auto").trim().parse().ok()).unwrap_or(0.0)
}

fn deployment(n: Node, base: Deployment) -> Deployment {
    Deployment {
        event: match text(n, "deployevent") {
            Some("launch") => DeployEvent::Launch,
            Some("ejection") => DeployEvent::Ejection,
            Some("apogee") => DeployEvent::Apogee,
            Some("altitude") => DeployEvent::Altitude,
            Some("lowerstageseparation") => DeployEvent::LowerStageSeparation,
            Some("never") => DeployEvent::Never,
            _ => base.event,
        },
        altitude: num(n, "deployaltitude").unwrap_or(base.altitude),
        delay: num(n, "deploydelay").unwrap_or(base.delay),
    }
}

fn separation(n: Node, base: Separation) -> Separation {
    Separation {
        event: match text(n, "separationevent") {
            Some("launch") => SeparationEvent::Launch,
            Some("ignition") => SeparationEvent::Ignition,
            Some("burnout") => SeparationEvent::Burnout,
            Some("ejection") => SeparationEvent::Ejection,
            Some("upperignition") => SeparationEvent::UpperIgnition,
            Some("altitudeascending") => SeparationEvent::AltitudeAscending,
            Some("apogee") => SeparationEvent::Apogee,
            Some("altitudedescending") => SeparationEvent::AltitudeDescending,
            Some("never") => SeparationEvent::Never,
            _ => base.event,
        },
        delay: num(n, "separationdelay").unwrap_or(base.delay),
        altitude: num(n, "separationaltitude").unwrap_or(base.altitude),
    }
}

/// Tube centres for a named cluster, in tube diameters.
pub fn cluster(name: &str) -> Vec<[f64; 2]> {
    let ring = |n: usize, r: f64, start: f64| {
        (0..n).map(move |i| {
            let a = start + 2.0 * std::f64::consts::PI * i as f64 / n as f64;
            [r * a.sin(), r * a.cos()]
        })
    };
    let quarter = std::f64::consts::FRAC_PI_4;
    let row = |n: usize| (0..n).map(|i| [i as f64 - (n - 1) as f64 / 2.0, 0.0]).collect();
    let star = |n: usize, r: f64, start: f64| std::iter::once([0.0, 0.0]).chain(ring(n, r, start)).collect();
    match name {
        "double" => row(2),
        "3-row" => row(3),
        "4-row" => row(4),
        "3-ring" => ring(3, 1.0 / 3f64.sqrt(), 0.0).collect(),
        "4-ring" => ring(4, 0.5f64.sqrt(), quarter).collect(),
        "5-ring" => ring(5, 1.0 / (2.0 * (std::f64::consts::PI / 5.0).sin()), 0.0).collect(),
        "6-ring" => ring(6, 1.0, 0.0).collect(),
        "3-star" => star(3, 1.0, 0.0),
        "4-star" => star(4, 1.0, quarter),
        "5-star" => star(5, 1.0, 0.0),
        "6-star" => star(6, 1.0, 0.0),
        "9-star" => star(8, 1.4, 0.0),
        "9-grid" => (0..9).map(|i| [1.4 * ((i % 3) as f64 - 1.0), 1.4 * ((i / 3) as f64 - 1.0)]).collect(),
        _ => vec![[0.0, 0.0]],
    }
}

struct Reader {
    next: u32,
    notes: Vec<String>,
    motors: BTreeMap<String, ThrustCurve>,
}

impl Reader {
    fn note(&mut self, s: String) {
        if !self.notes.contains(&s) {
            self.notes.push(s);
        }
    }

    fn mount(&mut self, n: Node) -> Option<Mount> {
        let m = child(n, "motormount")?;
        let ignition = |n: Node| {
            let kind = match text(n, "ignitionevent") {
                Some("launch") => Ignition::Launch,
                Some("ejectioncharge") => Ignition::Ejection,
                Some("burnout") => Ignition::Burnout,
                Some("never") => Ignition::Never,
                _ => Ignition::Automatic,
            };
            (kind, get(n, "ignitiondelay"))
        };
        let default = ignition(m);
        let mut motors = BTreeMap::new();
        for e in m.children().filter(|c| c.has_tag_name("motor")) {
            let Some(config) = e.attribute("configid") else { continue };
            let designation = text(e, "designation").unwrap_or("motor").to_string();
            let digest = text(e, "digest").unwrap_or("").to_string();
            let key = if self.motors.contains_key(&digest) {
                digest
            } else {
                self.note(format!("Motor {designation} has no thrust curve in the file; load its .eng or .rse"));
                designation
            };
            let (kind, wait) = m
                .children()
                .find(|c| c.has_tag_name("ignitionconfiguration") && c.attribute("configid") == Some(config))
                .map_or(default, ignition);
            motors.insert(
                config.to_string(),
                MountedMotor { motor: key, delay: num(e, "delay"), ignition: kind, ignition_delay: wait },
            );
        }
        Some(Mount { overhang: get(m, "overhang"), motors })
    }

    fn component(&mut self, n: Node) -> Option<Component> {
        let tag = n.tag_name().name();
        let name = text(n, "name").unwrap_or(tag).to_string();
        let shoulder = |p: &str| Shoulder {
            radius: get(n, &format!("{p}shoulderradius")),
            length: get(n, &format!("{p}shoulderlength")),
            thickness: get(n, &format!("{p}shoulderthickness")),
            capped: flag(n, &format!("{p}shouldercapped")),
        };
        let count = || num(n, "instancecount").unwrap_or(1.0).max(1.0) as u32;
        let spacing = || get(n, "instanceseparation");
        let filled = text(n, "thickness") == Some("filled");
        let mut length = num(n, "length").or(num(n, "packedlength")).unwrap_or(0.0);
        let kind = match tag {
            "stage" => {
                let base = separation(
                    n,
                    Separation { event: SeparationEvent::UpperIgnition, ..Separation::default() },
                );
                let per_config = n
                    .children()
                    .filter(|c| c.has_tag_name("separationconfiguration"))
                    .filter_map(|c| Some((c.attribute("configid")?.to_string(), separation(c, base))))
                    .collect();
                Kind::Stage { separation: base, per_config }
            }
            "nosecone" | "transition" => {
                let shape = match text(n, "shape") {
                    Some("ogive") => NoseShape::Ogive,
                    Some("ellipsoid") => NoseShape::Ellipsoid,
                    Some("power") => NoseShape::Power,
                    Some("parabolic") => NoseShape::Parabolic,
                    Some("haack") => NoseShape::Haack,
                    _ => NoseShape::Conical,
                };
                let flipped = flag(n, "isflipped");
                let nose = tag == "nosecone" && !flipped;
                Kind::Transition(Transition {
                    nose,
                    shape,
                    param: num(n, "shapeparameter").unwrap_or(shape.default_param()),
                    clipped: flag(n, "shapeclipped"),
                    fore: if nose { Some(0.0) } else { auto(n, "foreradius") },
                    aft: if flipped { Some(0.0) } else { auto(n, "aftradius") },
                    thickness: get(n, "thickness"),
                    filled,
                    fore_shoulder: shoulder("fore"),
                    aft_shoulder: shoulder("aft"),
                })
            }
            "bodytube" => {
                Kind::BodyTube { radius: auto(n, "radius"), thickness: get(n, "thickness"), filled, mount: self.mount(n) }
            }
            "innertube" => {
                let mut tubes = cluster(text(n, "clusterconfiguration").unwrap_or("single"));
                let radius = cached(n, "outerradius");
                let scale = num(n, "clusterscale").unwrap_or(1.0);
                // A lone tube may also sit off the centreline.
                let (r, dir) = (get(n, "radialposition"), get(n, "radialdirection").to_radians());
                if r > 0.0 && radius > 0.0 {
                    tubes.iter_mut().for_each(|t| {
                        t[0] += r * dir.cos() / (2.0 * radius * scale);
                        t[1] += r * dir.sin() / (2.0 * radius * scale);
                    });
                }
                Kind::InnerTube {
                    radius,
                    thickness: get(n, "thickness"),
                    cluster: tubes,
                    scale,
                    rotation: get(n, "clusterrotation").to_radians(),
                    mount: self.mount(n),
                }
            }
            "trapezoidfinset" | "ellipticalfinset" | "freeformfinset" => {
                let planform = match tag {
                    "trapezoidfinset" => Planform::Trapezoid {
                        root: get(n, "rootchord"),
                        tip: get(n, "tipchord"),
                        sweep: get(n, "sweeplength"),
                        height: get(n, "height"),
                    },
                    "ellipticalfinset" => Planform::Elliptical { root: get(n, "rootchord"), height: get(n, "height") },
                    _ => Planform::Freeform {
                        points: child(n, "finpoints")
                            .into_iter()
                            .flat_map(|p| p.children())
                            .filter_map(|p| Some([p.attribute("x")?.parse().ok()?, p.attribute("y")?.parse().ok()?]))
                            .collect(),
                    },
                };
                length = planform.root();
                let (tl, tp) = (get(n, "tablength"), get(n, "tabposition"));
                let relative = n
                    .children()
                    .filter(|c| c.has_tag_name("tabposition"))
                    .find_map(|c| c.attribute("relativeto"))
                    .unwrap_or("front");
                Kind::Fins(Fins {
                    planform,
                    count: num(n, "fincount").or(num(n, "instancecount")).unwrap_or(3.0).clamp(1.0, 64.0) as u32,
                    thickness: get(n, "thickness"),
                    section: match text(n, "crosssection") {
                        Some("airfoil") => FinSection::Airfoil,
                        Some("rounded") => FinSection::Rounded,
                        _ => FinSection::Square,
                    },
                    cant: get(n, "cant").to_radians(),
                    rotation: num(n, "rotation").or(num(n, "angleoffset")).unwrap_or(0.0).to_radians(),
                    tab_length: tl,
                    tab_height: get(n, "tabheight"),
                    tab_offset: match relative {
                        "end" | "bottom" => length - tl + tp,
                        "center" | "middle" => (length - tl) / 2.0 + tp,
                        _ => tp,
                    },
                    fillet_radius: get(n, "filletradius"),
                    fillet_density: child(n, "filletmaterial")
                        .and_then(|m| m.attribute("density")?.parse().ok())
                        .unwrap_or(0.0),
                })
            }
            "launchlug" => Kind::LaunchLug {
                radius: cached(n, "radius"),
                thickness: get(n, "thickness"),
                count: count(),
                spacing: spacing(),
            },
            "railbutton" => Kind::RailButton {
                outer: get(n, "outerdiameter"),
                inner: get(n, "innerdiameter"),
                height: get(n, "height"),
                base: get(n, "baseheight"),
                flange: get(n, "flangeheight"),
                count: count(),
                spacing: spacing(),
            },
            "centeringring" | "bulkhead" | "engineblock" | "tubecoupler" => Kind::Ring {
                kind: match tag {
                    "centeringring" => RingKind::CenteringRing,
                    "bulkhead" => RingKind::Bulkhead,
                    "engineblock" => RingKind::EngineBlock,
                    _ => RingKind::Coupler,
                },
                outer: auto(n, "outerradius"),
                inner: auto(n, "innerradius"),
                thickness: get(n, "thickness"),
                count: count(),
                spacing: spacing(),
            },
            "parachute" | "streamer" => {
                let canopy = if tag == "parachute" {
                    Canopy::Parachute {
                        diameter: get(n, "diameter"),
                        lines: get(n, "linecount") as u32,
                        line_length: get(n, "linelength"),
                        line_density: child(n, "linematerial")
                            .and_then(|m| m.attribute("density")?.parse().ok())
                            .unwrap_or(0.0),
                    }
                } else {
                    Canopy::Streamer { length: get(n, "striplength"), width: get(n, "stripwidth") }
                };
                let base = deployment(n, Deployment { event: DeployEvent::Ejection, altitude: 200.0, delay: 0.0 });
                let per_config = n
                    .children()
                    .filter(|c| c.has_tag_name("deploymentconfiguration"))
                    .filter_map(|c| Some((c.attribute("configid")?.to_string(), deployment(c, base))))
                    .collect();
                Kind::Recovery {
                    device: Recovery { canopy, cd: auto(n, "cd"), deploy: base, per_config },
                    radius: cached(n, "packedradius"),
                }
            }
            "shockcord" => Kind::ShockCord { cord_length: get(n, "cordlength"), radius: cached(n, "packedradius") },
            "masscomponent" => Kind::Mass { mass: get(n, "mass"), radius: cached(n, "packedradius") },
            "parallelstage" | "podset" | "tubefinset" => {
                let what = match tag {
                    "parallelstage" => "Strap-on boosters",
                    "podset" => "Pods",
                    _ => "Tube fins",
                };
                self.note(format!("{what} are not modelled yet, so '{name}' was left out; results will differ"));
                return None;
            }
            other => {
                self.note(format!("Component type '{other}' is unknown and was left out"));
                return None;
            }
        };

        self.next += 1;
        let mut c = Component::new(self.next, &name, kind, length);
        let pos = child(n, "axialoffset").or(child(n, "position"));
        c.offset = pos.and_then(|p| p.text()?.trim().parse().ok()).unwrap_or(0.0);
        c.anchor = match pos.and_then(|p| p.attribute("method").or(p.attribute("type"))) {
            Some("middle") => Anchor::Middle,
            Some("bottom") => Anchor::Bottom,
            Some("after") => Anchor::After,
            Some("absolute") => Anchor::Absolute,
            Some(_) => Anchor::Top,
            None => Anchor::After,
        };
        if let Some(m) = child(n, "material") {
            c.material = m.text().unwrap_or("").trim().into();
            c.density = m.attribute("density").and_then(|d| d.parse().ok()).unwrap_or(0.0);
        }
        c.roughness = match text(n, "finish") {
            Some("rough") => 500e-6,
            Some("roughunfinished") => 250e-6,
            Some("unfinished") => 150e-6,
            Some("smooth") => 20e-6,
            Some("optimum") => 5e-6,
            Some("polished") => 2e-6,
            Some("finishpolished") => 0.5e-6,
            Some("mirror") => 0.0,
            _ => 60e-6,
        };
        let paint = child(n, "appearance").and_then(|a| child(a, "paint")).or(child(n, "color"));
        if let Some(p) = paint {
            let ch = |k| p.attribute(k).and_then(|v| v.parse().ok());
            if let (Some(r), Some(g), Some(b)) = (ch("red"), ch("green"), ch("blue")) {
                c.color = [r, g, b];
            }
        }
        // Old files have one flag for all three overrides.
        let all = flag(n, "overridesubcomponents");
        let over = |v: &str, s: &str| Override { value: num(n, v), with_children: all || flag(n, s) };
        c.mass_override = over("overridemass", "overridesubcomponentsmass");
        c.cg_override = over("overridecg", "overridesubcomponentscg");
        c.cd_override = over("overridecd", "overridesubcomponentscd");
        c.children = child(n, "subcomponents")
            .into_iter()
            .flat_map(|s| s.children().filter(Node::is_element))
            .filter_map(|s| self.component(s))
            .collect();
        Some(c)
    }
}

fn parse(xml: &str, motors: BTreeMap<String, ThrustCurve>) -> Result<Import, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("The design is not valid XML: {e}"))?;
    let root = doc.root_element();
    let r = child(root, "rocket").ok_or("The file contains no rocket")?;
    let mut reader = Reader { next: 0, notes: vec![], motors };
    let stages: Vec<Component> = child(r, "subcomponents")
        .into_iter()
        .flat_map(|s| s.children().filter(Node::is_element))
        .filter_map(|s| reader.component(s))
        .filter(|c| matches!(c.kind, Kind::Stage { .. }))
        .collect();
    if stages.is_empty() {
        return Err("The rocket has no stages".into());
    }

    let mut configs: Vec<FlightConfig> = r
        .children()
        .filter(|c| c.has_tag_name("motorconfiguration"))
        .filter_map(|c| {
            let mut on = vec![true; stages.len()];
            for s in c.children().filter(|s| s.has_tag_name("stage")) {
                let i = s.attribute("number").and_then(|v| v.parse::<usize>().ok());
                if let Some(slot) = i.and_then(|i| on.get_mut(i)) {
                    *slot = s.attribute("active") != Some("false");
                }
            }
            let name = text(c, "name").unwrap_or("").to_string();
            Some((c.attribute("default") == Some("true"), FlightConfig { id: c.attribute("configid")?.into(), name, stages: on }))
        })
        .fold(Vec::new(), |mut v, (default, c)| {
            if default { v.insert(0, c) } else { v.push(c) }
            v
        });
    if configs.is_empty() {
        configs.push(FlightConfig { id: "main".into(), name: "Main".into(), stages: vec![true; stages.len()] });
    }
    let mut rocket = Rocket {
        name: text(r, "name").unwrap_or("Rocket").into(),
        stages,
        configs,
        motors: reader.motors,
        reference: match text(r, "referencetype") {
            Some("nosecone") => Reference::Nose,
            Some("custom") => Reference::Custom(get(r, "customreference")),
            _ => Reference::Maximum,
        },
        perfect_finish: false,
        next_id: reader.next,
    };
    // Name unnamed configurations after their motors.
    let labels: Vec<String> = rocket
        .configs
        .iter()
        .map(|c| {
            let names: Vec<&str> = rocket
                .mounts()
                .iter()
                .filter_map(|m| m.mount()?.motors.get(&c.id))
                .map(|m| rocket.motors.get(&m.motor).map_or(m.motor.as_str(), |x| x.name.as_str()))
                .collect();
            if names.is_empty() { "No motors".into() } else { names.join(" + ") }
        })
        .collect();
    for (c, label) in rocket.configs.iter_mut().zip(labels) {
        if c.name.is_empty() || c.name.contains("{motors}") || c.name.starts_with('[') {
            c.name = label;
        }
    }

    let sims = child(root, "simulations")
        .into_iter()
        .flat_map(|s| s.children().filter(|c| c.has_tag_name("simulation")))
        .filter_map(|s| {
            let c = child(s, "conditions")?;
            let d = Conditions::default();
            let speed = num(c, "windaverage").unwrap_or(d.wind_speed);
            let wind_direction = num(c, "winddirection").map_or(90.0, f64::to_degrees);
            let atmosphere = child(c, "atmosphere");
            let f = child(s, "flightdata");
            let saved = |k: &str| f.and_then(|f| f.attribute(k)?.parse::<f64>().ok()).filter(|v| v.is_finite());
            Some(StoredSim {
                name: text(s, "name").unwrap_or("Simulation").into(),
                config: text(c, "configid").unwrap_or("").into(),
                conditions: Conditions {
                    rod_length: num(c, "launchrodlength").unwrap_or(d.rod_length),
                    rod_angle: get(c, "launchrodangle"),
                    rod_direction: num(c, "launchroddirection").unwrap_or(90.0),
                    into_wind: flag(c, "launchintowind"),
                    wind_speed: speed,
                    wind_deviation: speed * get(c, "windturbulence"),
                    wind_direction,
                    altitude: get(c, "launchaltitude"),
                    latitude: num(c, "launchlatitude").unwrap_or(45.0),
                    temperature: atmosphere.and_then(|a| num(a, "basetemperature")),
                    pressure: atmosphere.and_then(|a| num(a, "basepressure")),
                    time_step: num(c, "timestep").unwrap_or(0.05),
                    coriolis: text(c, "geodeticmethod") != Some("flat"),
                    ..d
                },
                extensions: s
                    .descendants()
                    .filter(|e| e.has_tag_name("extension"))
                    .filter_map(|e| Some(e.attribute("extensionid")?.rsplit('.').next()?.to_string()))
                    .collect(),
                apogee: saved("maxaltitude"),
                max_velocity: saved("maxvelocity"),
                time_to_apogee: saved("timetoapogee"),
                flight_time: saved("flighttime"),
                landing_velocity: saved("groundhitvelocity"),
                rod_velocity: saved("launchrodvelocity"),
            })
        })
        .collect();
    Ok(Import { rocket, sims, notes: reader.notes })
}
