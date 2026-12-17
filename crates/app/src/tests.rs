//! Drives the real interface headlessly, through the same labels a user sees.
use crate::app::App;
use crate::doc::{Doc, Space};
use crate::theme;
use eframe::egui::{vec2, Key};
use egui_kittest::{kittest::Queryable, Harness};

fn start(files: &[String]) -> Harness<'static, App> {
    let mut first = true;
    let mut h = Harness::builder().with_size(vec2(1440.0, 900.0)).with_max_steps(400).with_step_dt(0.01).build_state(
        move |ctx, app: &mut App| {
            if std::mem::take(&mut first) {
                theme::apply(ctx);
            }
            app.frame(ctx);
        },
        App::new(files),
    );
    settle(&mut h);
    h
}

/// Steps are short: waiting for a slow computation must not outlast a message.
fn settle(h: &mut Harness<'static, App>) {
    h.run_steps(3);
    let begin = std::time::Instant::now();
    while doc(h).stale() {
        assert!(begin.elapsed().as_secs() < 60, "the background computation never finished");
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.run_steps(2);
    }
    h.run_steps(3);
}

fn doc<'a>(h: &'a Harness<'static, App>) -> &'a Doc {
    let a = h.state();
    &a.docs[a.current]
}

fn click(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_label(label).click();
    settle(h);
}

fn apogee(h: &Harness<'static, App>) -> f64 {
    doc(h).flight().unwrap().as_ref().unwrap().summary.apogee
}

#[test]
fn a_new_motor_goes_to_the_rocket_in_one_click_and_stays_linked() {
    let mut h = start(&[]);
    let before = apogee(&h);
    click(&mut h, "New Motor");
    click(&mut h, "Add Grain");
    assert_eq!(doc(&h).project.designs[1].motor.grains.len(), 4);
    assert_eq!(apogee(&h), before, "not installed yet");
    click(&mut h, "Use in Rocket");
    assert_eq!(doc(&h).space, Space::Rocket);
    let four = apogee(&h);
    assert!(four > before * 1.1, "{four} {before}");
    // Editing the motor afterwards changes the flight without reinstalling.
    h.key_press(Key::Num1);
    settle(&mut h);
    click(&mut h, "Delete Grain");
    click(&mut h, "Delete Grain");
    assert!(apogee(&h) < before, "{} {before}", apogee(&h));
    let edits = doc(&h).history.len();
    click(&mut h, "Undo");
    click(&mut h, "Undo");
    assert!((apogee(&h) - four).abs() < 1e-9);
    assert_eq!(doc(&h).history.len(), edits);
}

#[test]
fn every_command_that_needs_no_dialog_runs() {
    for (space, key) in [(Space::Motor, Key::Num1), (Space::Rocket, Key::Num2), (Space::Flight, Key::Num3)] {
        for tab in crate::app::ribbon(space) {
            for c in tab.1.iter().flat_map(|g| g.1) {
                if ["Open", "Save", "Load", "Burn CSV", "Flight CSV"].iter().any(|w| c.label.starts_with(w)) {
                    continue;
                }
                let mut h = start(&[]);
                h.key_press(key);
                settle(&mut h);
                (c.run)(h.state_mut());
                settle(&mut h);
                let d = doc(&h);
                assert!(d.out_of.is_some(), "{}", c.id);
                // Everything the command selected can be inspected in every workspace.
                for k in [Key::Num1, Key::Num2, Key::Num3] {
                    h.key_press(k);
                    settle(&mut h);
                }
            }
        }
    }
}

#[test]
fn every_part_has_an_inspector() {
    let mut h = start(&[]);
    h.key_press(Key::Num2);
    settle(&mut h);
    let mut ids = vec![];
    doc(&h).project.rocket.stages[0].walk(&mut |c| ids.push(c.id));
    let before = doc(&h).project.clone();
    for id in ids {
        let i = h.state().current;
        h.state_mut().docs[i].component = Some(id);
        settle(&mut h);
    }
    assert!(doc(&h).project == before, "looking at a part must not change it");
}

#[test]
fn command_search_switches_workspace() {
    let mut h = start(&[]);
    h.key_press(Key::S);
    settle(&mut h);
    h.event(eframe::egui::Event::Text("parachute".into()));
    h.run_steps(3);
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(doc(&h).space, Space::Rocket);
    assert!(doc(&h).project.rocket.find(doc(&h).component.unwrap()).unwrap().name == "Parachute");
}

#[test]
fn configurations_show_the_motor_they_fly() {
    let mut h = start(&[]);
    let curve = doc(&h).curves().into_values().next().unwrap();
    let d = &mut h.state_mut().docs[0];
    // As imported: the configuration is named after a motor that is then replaced.
    d.project.rocket.motors.insert("old".into(), rc_flight::ThrustCurve { name: "M2410".into(), ..curve });
    d.project.rocket.configs[0].name = "M2410".into();
    d.project.rocket.unname_motor_configs();
    settle(&mut h);
    let label = |h: &Harness<'static, App>| doc(h).config_choices()[0].1.clone();
    let motor = doc(&h).burn().unwrap().result.designation();
    assert_eq!(label(&h), format!("Example 54 mm  {motor}"));
    let d = &mut h.state_mut().docs[0];
    d.project.rocket.configs[0].name = "Windy day".into();
    d.project.rocket.unname_motor_configs();
    assert_eq!(label(&h), format!("Windy day · Example 54 mm  {motor}"));
}

#[test]
fn an_estimated_case_mass_is_reported_until_it_is_entered() {
    let mut h = start(&[]);
    click(&mut h, "Use in Rocket");
    assert!(h.state().toast.as_ref().unwrap().0.contains("estimated case mass"));
    let hw = &mut h.state_mut().docs[0].project.designs[0].motor.hardware;
    hw.mass = 0.5;
    hw.estimated = false;
    h.key_press(Key::Num1);
    settle(&mut h);
    click(&mut h, "Use in Rocket");
    assert!(!h.state().toast.as_ref().unwrap().0.contains("estimated"));
}

#[test]
fn a_static_test_is_compared_and_flown() {
    let path = std::env::temp_dir().join(format!("rocketcraft-static-{}.csv", std::process::id()));
    let mut text = String::from("Time(s),Thrust(N)\n");
    let curve = doc(&start(&[])).curves().into_values().next().unwrap();
    // Ten percent less thrust than simulated, after half a second of silence.
    (0..2500).for_each(|i| text += &format!("{},{}\n", i as f64 * 0.002, 0.9 * curve.thrust_at(i as f64 * 0.002 - 0.5)));
    std::fs::write(&path, text).unwrap();
    let mut h = start(&[path.to_string_lossy().into_owned()]);
    std::fs::remove_file(&path).unwrap();
    let before = apogee(&start(&[]));
    h.get_by_label("Find burn");
    let b = doc(&h).burn().unwrap().clone();
    let measured = b.measured.as_ref().unwrap().as_ref().unwrap();
    assert!((measured.impulse() / (0.9 * curve.impulse()) - 1.0).abs() < 0.01);
    // Opening the file is enough to fly the measured thrust.
    click(&mut h, "Use in Rocket");
    assert_eq!(doc(&h).space, Space::Rocket);
    assert!(apogee(&h) < before, "{} {before}", apogee(&h));
    assert!(doc(&h).config_choices()[0].1.contains("measured"));
    let i = h.state().current;
    let saved = serde_json::to_string(&h.state().docs[i].project).unwrap();
    assert!(serde_json::from_str::<rc_flight::project::Project>(&saved).unwrap() == doc(&h).project);
    h.key_press(Key::Num1);
    settle(&mut h);
    h.get_by_value("Measured thrust").click();
    settle(&mut h);
    click(&mut h, "Simulated thrust");
    assert_eq!(apogee(&h), before);
}

#[test]
fn the_flight_time_does_not_reach_the_motor_chart() {
    let mut h = start(&[]);
    h.key_press(Key::Num3);
    settle(&mut h);
    h.state_mut().docs[0].time = Some(50.0);
    settle(&mut h);
    assert_eq!(doc(&h).time, Some(50.0));
    click(&mut h, "Fit chart");
    h.key_press(Key::Num1);
    settle(&mut h);
    assert_eq!(doc(&h).time, None);
    click(&mut h, "Fit chart");
}

#[test]
fn a_newer_release_is_offered_but_never_forced() {
    use crate::update::{Release, State};
    let mut h = start(&[]);
    assert!(h.query_by_label_contains("Update to").is_none());
    let r = Release { version: "99.0.0".into(), notes: "**Faster**".into(), package: None };
    h.state().updater.set(State::Available(r));
    settle(&mut h);
    assert!(!h.state().updater.open, "nothing opens by itself");
    click(&mut h, "Update to 99.0.0");
    h.get_by_label("Faster");
    h.get_by_label("Open download page");
    assert!(h.query_by_label("Update and restart").is_none(), "this build cannot replace itself");
    click(&mut h, "Later");
    assert!(!h.state().updater.open);
    h.get_by_label("Update to 99.0.0");
}

#[test]
fn cancelling_an_update_answers_at_once() {
    use crate::update::{Release, State};
    let mut h = start(&[]);
    let r = Release { version: "99.0.0".into(), notes: String::new(), package: None };
    // No thread runs here, as when the server is silent.
    h.state().updater.set(State::Installing(r));
    h.state_mut().updater.open = true;
    settle(&mut h);
    click(&mut h, "Cancel");
    h.get_by_label("RocketCraft 99.0.0 is available");
}

#[test]
fn cancelling_the_close_also_cancels_the_restart() {
    let mut h = start(&[]);
    h.state_mut().updater.relaunch = true;
    h.state_mut().closing = Some(0);
    settle(&mut h);
    click(&mut h, "Cancel");
    assert!(!h.state().updater.relaunch);
}

#[test]
fn about_shows_the_copyright_and_closes() {
    let mut h = start(&[]);
    if cfg!(target_os = "macos") {
        let ctx = h.ctx.clone();
        crate::chrome::open_about(h.state_mut(), &ctx);
        settle(&mut h);
    } else {
        click(&mut h, "File");
        click(&mut h, "About RocketCraft");
    }
    h.get_by_label("(c) 2026 Shohei Aoki");
    click(&mut h, "Close");
    assert!(h.state().about.is_none());
}

#[test]
fn unreadable_files_are_reported() {
    let h = start(&["/nonexistent/a.ork".into(), "/nonexistent/b.txt".into()]);
    assert!(h.state().toast.as_ref().is_some_and(|t| t.1));
}

/// Real designs: an openMotor motor flown in an OpenRocket rocket.
#[test]
fn opens_upstream_files() {
    let (Some(m), Some(r)) = (std::env::var_os("OPENMOTOR_DIR"), std::env::var_os("OPENROCKET_DIR")) else { return };
    let path = |a: std::ffi::OsString, b: &str| std::path::PathBuf::from(a).join(b).to_string_lossy().into_owned();
    let ork = path(r, "core/src/main/resources/datafiles/examples/Two stage high power rocket.ork");
    let mut h = start(&[ork, path(m, "test/data/regression/star/motor.ric")]);
    let saved = doc(&h).project.sims[0].saved.unwrap().apogee.unwrap();
    assert!((apogee(&h) / saved - 1.0).abs() < 0.01);
    click(&mut h, "Use in Rocket");
    assert!(doc(&h).flight().is_some());
    h.key_press(Key::Num2);
    settle(&mut h);
}
