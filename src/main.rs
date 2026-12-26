mod pin;
mod ui;
use anyhow::Result;
use indigo_desktop::{service, session};
use std::io::{self, BufRead, BufReader, Write};
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|s| s == a);
    let demo = has("--demo");
    if has("--service") {
        return service::run(demo);
    }
    if has("--bridge") {
        let mut s = session(demo)?;
        let read = BufReader::new(s.try_clone()?);
        std::thread::spawn(move || {
            let mut previous = String::new();
            for line in read.lines().map_while(Result::ok) {
                let Ok(mut state) = serde_json::from_str::<indigo_desktop::Snapshot>(&line) else {
                    break;
                };
                state.logs.clear();
                state.tags.clear();
                for item in &mut state.items {
                    item.states.clear();
                }
                state.items.retain(|d| {
                    d.kind == "Device"
                        && (d.category == "Sensor"
                            || (d.controllable
                                && matches!(d.category.as_str(), "Light" | "Switch")))
                });
                let Ok(frame) = serde_json::to_string(&state) else {
                    break;
                };
                if previous != frame {
                    if writeln!(io::stdout(), "{frame}").is_err() {
                        break;
                    }
                    previous = frame;
                }
            }
            std::process::exit(0)
        });
        for line in io::stdin().lock().lines() {
            if let Ok(cmd) = serde_json::from_str::<indigo_desktop::Command>(&line?)
                && matches!(
                    cmd,
                    indigo_desktop::Command::Power { .. }
                        | indigo_desktop::Command::Brightness { .. }
                        | indigo_desktop::Command::Pin { .. }
                )
            {
                writeln!(s, "{}", serde_json::to_string(&cmd)?)?;
            }
        }
        return Ok(());
    }
    if has("--setup") {
        let path = std::env::current_exe()?.with_file_name("indigo-setup");
        anyhow::ensure!(
            std::process::Command::new(path).status()?.success(),
            "Connection setup failed"
        );
        return Ok(());
    }
    if has("--help") {
        println!("indigo-desktop [--demo] [--states] [--setup | --bridge | --event-log]");
        return Ok(());
    }
    ui::launch(demo)
}
