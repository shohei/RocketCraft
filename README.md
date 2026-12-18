<img src="crates/app/assets/icon.png" width="128" alt="">

# RocketCraft

English | [日本語](README.ja.md)

**[Web site and downloads](https://shohei.github.io/RocketCraft/)** | **[Tutorial video](https://www.youtube.com/watch?v=mKC5-bjYEUs)** (4 min)

A desktop app that combines solid rocket motor design with rocket flight simulation.
The calculations of [openMotor](https://github.com/reilleya/openMotor) and [OpenRocket](https://github.com/openrocket/openrocket) are rewritten in Rust and connected directly.

![Motor](docs/motor.png)
![Rocket](docs/rocket.png)
![Flight](docs/flight.png)

## Installing on Linux

```sh
# Ubuntu, Debian
sudo curl -fsSLo /usr/share/keyrings/rocketcraft.gpg https://shohei.github.io/RocketCraft/rocketcraft.gpg
echo "deb [signed-by=/usr/share/keyrings/rocketcraft.gpg] https://shohei.github.io/RocketCraft/apt stable main" | sudo tee /etc/apt/sources.list.d/rocketcraft.list
sudo apt update
sudo apt install rocketcraft
# Fedora, RHEL 9
sudo curl -fsSLo /etc/yum.repos.d/rocketcraft.repo https://shohei.github.io/RocketCraft/rocketcraft.repo
sudo dnf install rocketcraft
```

This works on x86_64 and arm64. The signing key's fingerprint is `3504 04C5 9ED0 90F5 2D3A A40B 8899 E6CF BC67 2C68`. The commands are `rocketcraft` and `rocketcraft-cli`.

## Running

```sh
cargo run --release -p rocketcraft            # GUI
cargo run --release -p rocketcraft-cli -- --help
```

To build the distribution packages (a universal macOS `.dmg` and a Windows x64 `.zip`), run `scripts/package.sh` on a Mac. They are written to `dist/`.
The required tools are listed at the top of the script.
For the Linux packages (`.deb` and `.rpm`, x86_64 and arm64), run `scripts/package-linux.sh`. It needs only Docker. To build them on a faster Linux machine, put its SSH name in `~/.config/rocketcraft/linux-host`.
`scripts/package-all.sh` runs both at the same time.
Then `scripts/package-linux-repo.sh --publish` signs them and puts them in the apt and dnf repository, together with the [web site](https://shohei.github.io/RocketCraft/) from `site/`. Make the GitHub release first, because the site links to its files. It needs the signing key in `~/.config/rocketcraft`.
After a change to `site/` alone, `scripts/package-linux-repo.sh --publish-site` publishes only the web site, without Docker.

## Usage

1. **Motor**: edit the grains and nozzle, or open an openMotor `.ric` file.
2. **Use in Rocket**: install the motor in the rocket and go to **Rocket**. No export is needed.
3. **Flight**: see the results. Later edits to the motor recalculate the flight automatically.

Edit the airframe in **Rocket**, or open an OpenRocket `.ork` file. You can also open files by drag and drop.
A `.ric` file does not contain the case dimensions or mass, so RocketCraft fills in estimates. **Replace them with the real values under Case.** They affect the flight results.

### Static tests

In **Motor > Static Test**, open a CSV file with a time and a thrust column. The measured curve is drawn over the simulated one, with total impulse, burn time, thrust and Isp side by side.
Flights with this motor then use the measured thrust; set **Fly on** to **Simulated thrust** to go back. **Save Measured .eng** exports it. Propellant mass, case and nozzle are taken from the design.
Units are read from the headings (`s`, `ms`, `N`, `kN`, `kgf`, `lbf` and so on). Without headings, the first two columns are seconds and newtons.

### OpenRocket

**Rocket > Save .ork** exports the rocket, its motors and flights. OpenRocket 24.12 and earlier do not read thrust curves from `.ork` files, so add the motor's `.eng` file to OpenRocket as well.

| Key | Action |
|---|---|
| `1` `2` `3` | Switch workspace |
| `S` | Search commands |
| `Space` | Play the burn or flight |
| Drag / right-drag / scroll | Rotate / pan / zoom |

The CLI connects motor and rocket in the same way.

```sh
rocketcraft-cli fly rocket.ork --motor motor.ric --csv flight.csv
```

## Supported files

| Format | Read | Write |
|---|---|---|
| `.rcraft` (project) | Yes | Yes |
| `.ric` (openMotor) | Yes | Yes |
| `.ork` (OpenRocket) | Yes | Yes |
| `.eng` | Yes | Yes |
| `.rse` | Yes | No |
| CSV | Static test thrust | Burn and flight results |

## Accuracy

- **Burn**: compared with 18 motors from openMotor's regression tests, the largest difference is 0.86%.
- **Flight**: across the 41 flights in OpenRocket's bundled examples whose features are all supported, apogee differs from the stored value by 0.16% on average and 0.52% at most. The examples are those of OpenRocket 26.11 beta.
- **CP**: fin-body interference follows OpenRocket 26.11 (NACA Report 1307). OpenRocket 24.12 and earlier use a smaller fin lift, so they place the CP further forward.

To reproduce this, check out the upstream repositories and run:

```sh
OPENMOTOR_DIR=../openMotor OPENROCKET_DIR=../openrocket cargo test --workspace -- --nocapture
```

This shows agreement with the original software. It does not guarantee agreement with real flights.

## Not supported

- Strap-on boosters, pods and tube fins: RocketCraft warns when loading them and leaves those parts out of the calculation. The results will be far off.
- OpenRocket extensions and scripts (air start, roll control and so on): they are not run, and the app tells you so.
- Databases of parts and commercial motors, optimization, printing, and multi-level wind.

## Updates

When a newer release is out, **Update to x.y.z** appears at the top right. Click it, then **Update and restart**: RocketCraft downloads the release, checks its SHA-256 against the value GitHub states, replaces itself and starts again. You are asked about unsaved projects first. **File > Check for Updates** looks right away.

- At startup, and once a day while open, RocketCraft asks GitHub for the latest release. It sends nothing about you or your designs. The update window has a checkbox to turn this off.
- On macOS, the app must be in a folder you can write to, such as Applications. `rocketcraft-cli` is not updated there; on Windows it is, when it sits beside the app.
- On Linux, RocketCraft shows that a newer version is out but does not install it. `sudo apt update && sudo apt upgrade` or `sudo dnf upgrade` does.
- Version 0.1.2 and earlier cannot update themselves. Install the next version by hand once.

## Structure

| Crate | Contents |
|---|---|
| `crates/motor` | Internal ballistics |
| `crates/flight` | Airframe, aerodynamics, 6-DOF flight, and the link to the motor |
| `crates/app` | GUI |
| `crates/cli` | Command line |

## Safety

Do not build or ignite a motor, or launch a rocket, on the basis of these results alone. The built-in propellants use typical values, not measured ones. Follow the law and the rules of your launch site.

## Citation

If you use RocketCraft in a paper or report, please cite the version you used:

> Aoki, S. (2026). *RocketCraft* (Version x.y.z) [Computer software]. Zenodo. https://doi.org/10.5281/zenodo.25336398

This DOI stands for all versions. [Zenodo](https://doi.org/10.5281/zenodo.25336398) also lists one for each version from 0.1.8 on.
**Cite this repository** on the GitHub page gives the same for the latest version as APA or BibTeX, from [CITATION.cff](CITATION.cff).
Please also cite [openMotor](https://github.com/reilleya/openMotor) and [OpenRocket](https://github.com/openrocket/openrocket), whose calculations RocketCraft is based on.

## License

(c) 2026 Shohei Aoki. Released under [GPL-3.0](LICENSE) (`GPL-3.0-only`).
openMotor and OpenRocket are both GPL-3.0, and this software is a derivative work of them.
The screen layout is modelled on [SolidCraft](https://github.com/tangency-labs/solidcraft). RocketCraft contains none of SolidCraft's code, name, logo or icons, and is not affiliated with it.
