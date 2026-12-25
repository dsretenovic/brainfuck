//! `turbofuck update`: moves to the latest release through whatever installed it.
//!
//! The channel comes from where the executable really is, after following
//! links: Homebrew's `bin/turbofuck` is only a link into its `Cellar`.

use std::cmp::Ordering;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const LATEST_RELEASE: &str = "https://github.com/dsretenovic/turbofuck/releases/latest";
const INSTALLER_SH: &str =
    "https://github.com/dsretenovic/turbofuck/releases/latest/download/turbofuck-installer.sh";
const INSTALLER_PS1: &str =
    "https://github.com/dsretenovic/turbofuck/releases/latest/download/turbofuck-installer.ps1";
/// Where a version's WinGet manifest appears once Microsoft has accepted it.
const WINGET_MANIFESTS: &str = "https://raw.githubusercontent.com/microsoft/winget-pkgs/master/manifests/d/dsretenovic/turbofuck";
/// The folder WinGet keeps turbofuck in, for one user, for the whole machine or
/// under a root set in its settings. Those roots can be anywhere.
const WINGET_FOLDER: &str = "dsretenovic.turbofuck_Microsoft.Winget.Source_8wekyb3d8bbwe";
const TIMEOUT_SECONDS: &str = "10";

/// How turbofuck was installed.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Channel {
    Homebrew,
    WinGet,
    Cargo,
    /// Built from source (`target/debug` or `target/release`), so there's nothing to update.
    LocalBuild,
    /// The one-line installer, which put turbofuck in this folder.
    Installer(PathBuf),
}

impl Channel {
    /// Tells the channel from the executable's resolved path. `cargo_bin` is
    /// Cargo's `bin` folder, resolved the same way, if there is one.
    fn of(executable: &Path, cargo_bin: Option<&Path>) -> Self {
        let path = executable.to_string_lossy().replace('\\', "/");
        let folder = executable.parent().unwrap_or(Path::new(""));
        if path.contains("/Cellar/turbofuck/") {
            Self::Homebrew
        } else if path
            .split('/')
            .any(|part| part.eq_ignore_ascii_case(WINGET_FOLDER))
        {
            Self::WinGet
        } else if cargo_bin == Some(folder) {
            Self::Cargo
        } else if is_local_build(&path) {
            Self::LocalBuild
        } else {
            Self::Installer(folder.to_path_buf())
        }
    }
}

/// `.../target/release/turbofuck`, `.../target/debug/turbofuck` or
/// `.../target/<triple>/release/turbofuck`.
fn is_local_build(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let count = parts.len();
    count >= 3
        && matches!(parts[count - 2], "debug" | "release")
        && parts[..count - 2].contains(&"target")
}

/// The command that updates turbofuck through its channel.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Plan {
    /// What does the update, as the user knows it.
    manager: &'static str,
    program: &'static str,
    args: Vec<String>,
    /// `TURBOFUCK_INSTALL_DIR` for the installer, so it replaces this copy.
    install_dir: Option<PathBuf>,
    /// Windows can't replace a running program, so turbofuck starts this and exits.
    detach: bool,
}

/// What updates turbofuck on this channel; nothing for a local build.
fn plan(channel: &Channel, windows: bool) -> Option<Plan> {
    let package = |manager, program, args: &[&str], detach| {
        Some(Plan {
            manager,
            program,
            args: args.iter().map(ToString::to_string).collect(),
            install_dir: None,
            detach,
        })
    };
    let installer = |folder: &PathBuf, program, args: &[&str]| {
        Some(Plan {
            install_dir: Some(folder.clone()),
            ..package("the installer", program, args, windows)?
        })
    };
    match channel {
        Channel::Homebrew => package(
            "Homebrew",
            "brew",
            &["upgrade", "dsretenovic/tap/turbofuck"],
            false,
        ),
        Channel::WinGet => package(
            "WinGet",
            "winget",
            &["upgrade", "--id", "dsretenovic.turbofuck"],
            true,
        ),
        Channel::Cargo => package(
            "Cargo",
            "cargo",
            &["install", env!("CARGO_PKG_NAME"), "--locked"],
            windows,
        ),
        Channel::LocalBuild => None,
        Channel::Installer(folder) if windows => {
            let script = format!("irm {INSTALLER_PS1} | iex");
            installer(folder, "powershell", &["-NoProfile", "-Command", &script])
        }
        Channel::Installer(folder) => {
            // Download first, so a failed download fails the update instead of
            // piping nothing into `sh`, which would succeed.
            let script =
                format!("script=$(curl -fsSL {INSTALLER_SH}) && printf '%s\\n' \"$script\" | sh");
            installer(folder, "sh", &["-c", &script])
        }
    }
}

/// A version as three numbers, so 1.10.0 is newer than 1.9.0.
fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.split('.').map(|part| part.parse::<u64>().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

/// The version that GitHub's `releases/latest` redirect points at, such as
/// `https://github.com/dsretenovic/turbofuck/releases/tag/v1.4.0`.
fn version_from_redirect(address: &str) -> Option<&str> {
    let (_, version) = address.rsplit_once("/releases/tag/v")?;
    parse_version(version).map(|_| version)
}

/// Runs `turbofuck update`.
pub fn run() -> Result<(), String> {
    let current = env!("CARGO_PKG_VERSION");
    let executable = env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|error| format!("can't tell where turbofuck is installed: {error}"))?;
    let channel = Channel::of(&executable, cargo_bin().as_deref());
    let Some(plan) = plan(&channel, cfg!(windows)) else {
        return Err(format!(
            "{} is a local build; update it with `git pull` and `cargo build --release`",
            executable.display()
        ));
    };

    let latest =
        latest_version().map_err(|error| format!("can't check the latest release: {error}"))?;
    match parse_version(&latest).cmp(&parse_version(current)) {
        Ordering::Less => {
            println!("turbofuck {current} is newer than the latest release, {latest}.");
            return Ok(());
        }
        Ordering::Equal => {
            println!("turbofuck {current} is the latest version.");
            return Ok(());
        }
        Ordering::Greater => {}
    }
    if channel == Channel::WinGet
        && !on_winget(&latest)
            .map_err(|error| format!("can't check WinGet for {latest}: {error}"))?
    {
        println!(
            "turbofuck {latest} is out, but not on WinGet yet: Microsoft reviews each new version first, \
             which can take a few days."
        );
        return Ok(());
    }

    println!(
        "Updating turbofuck {current} to {latest} with {}.",
        plan.manager
    );
    let mut command = update_command(&plan, &latest);
    if plan.detach {
        command
            .spawn()
            .map_err(|error| format!("can't start {}: {error}", plan.program))?;
        println!(
            "{} finishes the update in this window once turbofuck has exited.",
            plan.manager
        );
        return Ok(());
    }
    let status = command
        .status()
        .map_err(|error| format!("can't run {}: {error}", plan.program))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{} didn't finish the update ({status})",
            plan.manager
        ))
    }
}

fn update_command(plan: &Plan, version: &str) -> Command {
    let mut command = Command::new(plan.program);
    command.args(&plan.args);
    if let Some(folder) = &plan.install_dir {
        command
            .env("TURBOFUCK_INSTALL_DIR", without_verbatim_prefix(folder))
            // A version pinned earlier must not undo the check for a newer one.
            .env("TURBOFUCK_VERSION", version);
    }
    command
}

fn latest_version() -> Result<String, String> {
    let (status, redirect) = ask(LATEST_RELEASE)?;
    version_from_redirect(&redirect)
        .map(str::to_owned)
        .ok_or_else(|| format!("GitHub answered {status} without a release"))
}

fn on_winget(version: &str) -> Result<bool, String> {
    let manifest = format!("{WINGET_MANIFESTS}/{version}/dsretenovic.turbofuck.yaml");
    match ask(&manifest)?.0.as_str() {
        "200" => Ok(true),
        "404" => Ok(false),
        status => Err(format!("its manifests answered {status}")),
    }
}

/// Asks for a page and returns its status and where it redirects to, if it does.
///
/// curl does the asking: macOS and Windows come with it, the installer needs it
/// anyway, and it follows the system's certificates and proxy settings.
fn ask(address: &str) -> Result<(String, String), String> {
    let nowhere = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let output = Command::new("curl")
        .args(["--silent", "--show-error", "--max-time", TIMEOUT_SECONDS])
        // Even if the user's own curl settings say to follow redirects.
        .arg("--no-location")
        .args(["--output", nowhere])
        .args(["--write-out", "%{http_code} %{redirect_url}", address])
        .output()
        .map_err(|error| format!("can't run curl: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let answer = String::from_utf8_lossy(&output.stdout);
    let (status, redirect) = answer.split_once(' ').unwrap_or((&answer, ""));
    Ok((status.to_owned(), redirect.to_owned()))
}

/// Cargo's `bin` folder: `$CARGO_HOME/bin`, by default `~/.cargo/bin`.
fn cargo_bin() -> Option<PathBuf> {
    let set = |name| env::var_os(name).filter(|value| !value.is_empty());
    let cargo_home = set("CARGO_HOME").map(PathBuf::from).or_else(|| {
        set("HOME")
            .or_else(|| set("USERPROFILE"))
            .map(|home| PathBuf::from(home).join(".cargo"))
    })?;
    fs::canonicalize(cargo_home.join("bin")).ok()
}

/// Windows resolves paths to `\\?\C:\...`, which the installer would also
/// write into the user's `PATH`; it gets the ordinary form instead.
fn without_verbatim_prefix(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(path: &str) -> Channel {
        Channel::of(Path::new(path), Some(Path::new("/home/me/.cargo/bin")))
    }

    #[test]
    fn homebrew_keeps_turbofuck_in_its_cellar() {
        for path in [
            "/opt/homebrew/Cellar/turbofuck/1.0.0/bin/turbofuck",
            "/usr/local/Cellar/turbofuck/1.0.0/bin/turbofuck",
            "/home/linuxbrew/.linuxbrew/Cellar/turbofuck/1.0.0/bin/turbofuck",
        ] {
            assert_eq!(channel(path), Channel::Homebrew, "{path}");
        }
    }

    #[test]
    fn winget_keeps_turbofuck_in_a_folder_of_its_own() {
        for root in [
            r"C:\Users\me\AppData\Local\Microsoft\WinGet\Packages",
            r"C:\Program Files\WinGet\Packages",
            r"D:\portable",
            r"\\?\C:\Program Files\WinGet\Packages",
        ] {
            let path = format!(r"{root}\{WINGET_FOLDER}\turbofuck.exe");
            assert_eq!(channel(&path), Channel::WinGet, "{path}");
        }
        // winget install --location puts turbofuck straight into the folder.
        for path in [
            r"D:\tools\turbofuck.exe",
            r"C:\Program Files\WinGet\Packages\another.package\turbofuck.exe",
        ] {
            assert!(matches!(channel(path), Channel::Installer(_)), "{path}");
        }
    }

    #[test]
    fn local_builds_are_not_updated() {
        for path in [
            "/home/me/turbofuck/target/release/turbofuck",
            "/home/me/turbofuck/target/debug/turbofuck",
            "/home/me/turbofuck/target/aarch64-apple-darwin/release/turbofuck",
            r"C:\src\turbofuck\target\release\turbofuck.exe",
        ] {
            assert_eq!(channel(path), Channel::LocalBuild, "{path}");
        }
        assert_eq!(plan(&Channel::LocalBuild, false), None);
    }

    #[test]
    fn cargo_and_the_installer_are_told_apart_by_folder() {
        assert_eq!(channel("/home/me/.cargo/bin/turbofuck"), Channel::Cargo);
        for folder in ["/home/me/.local/bin", "/usr/local/bin"] {
            assert_eq!(
                channel(&format!("{folder}/turbofuck")),
                Channel::Installer(folder.into())
            );
        }
    }

    #[test]
    fn each_channel_updates_with_its_own_tool() {
        for (channel, windows, line, detach) in [
            (
                Channel::Homebrew,
                false,
                "brew upgrade dsretenovic/tap/turbofuck",
                false,
            ),
            (
                Channel::WinGet,
                true,
                "winget upgrade --id dsretenovic.turbofuck",
                true,
            ),
            (
                Channel::Cargo,
                false,
                "cargo install turbofuck --locked",
                false,
            ),
            (
                Channel::Cargo,
                true,
                "cargo install turbofuck --locked",
                true,
            ),
        ] {
            let plan = plan(&channel, windows).unwrap();
            assert_eq!(format!("{} {}", plan.program, plan.args.join(" ")), line);
            assert_eq!(plan.detach, detach, "{line}");
        }
    }

    #[test]
    fn the_installer_replaces_the_copy_that_runs() {
        let channel = Channel::Installer("/home/me/.local/bin".into());
        for (windows, program, script) in [
            (false, "sh", INSTALLER_SH),
            (true, "powershell", INSTALLER_PS1),
        ] {
            let plan = plan(&channel, windows).unwrap();
            assert_eq!(plan.program, program);
            assert!(plan.args.last().unwrap().contains(script));
            assert_eq!(plan.detach, windows);

            let command = update_command(&plan, "1.4.0");
            let variables: Vec<_> = command.get_envs().collect();
            for (name, value) in [
                ("TURBOFUCK_INSTALL_DIR", "/home/me/.local/bin"),
                ("TURBOFUCK_VERSION", "1.4.0"),
            ] {
                assert!(variables.contains(&(name.as_ref(), Some(value.as_ref()))));
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_download_runs_no_part_of_the_installer() {
        use std::os::unix::fs::PermissionsExt;

        let folder = env::temp_dir().join(format!("turbofuck-update-test-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let curl = folder.join("curl");
        let install = |exit_code: u8| {
            let script = format!(
                "#!/bin/sh\necho 'echo \"$TURBOFUCK_VERSION\" > \"$TURBOFUCK_INSTALL_DIR/ran\"'\nexit {exit_code}\n"
            );
            fs::write(&curl, script).unwrap();
            fs::set_permissions(&curl, fs::Permissions::from_mode(0o755)).unwrap();
            let plan = plan(&Channel::Installer(folder.clone()), false).unwrap();
            let path = format!("{}:/usr/bin:/bin", folder.display());
            let status = update_command(&plan, "1.4.0").env("PATH", path).status();
            (
                status.unwrap().code(),
                fs::read_to_string(folder.join("ran")).ok(),
            )
        };
        let failed = install(22);
        let worked = install(0);
        fs::remove_dir_all(&folder).unwrap();

        assert_eq!(failed, (Some(22), None));
        assert_eq!(worked, (Some(0), Some("1.4.0\n".to_owned())));
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert_eq!(parse_version("1.10.0"), Some((1, 10, 0)));
        assert!(parse_version("1.10.0") > parse_version("1.9.9"));
        for text in ["1.2", "1.2.3.4", "v1.2.3", "1.2.x", ""] {
            assert_eq!(parse_version(text), None, "{text}");
        }
    }

    #[test]
    fn the_latest_release_comes_from_the_redirect() {
        let releases = "https://github.com/dsretenovic/turbofuck/releases";
        assert_eq!(
            version_from_redirect(&format!("{releases}/tag/v1.4.0")),
            Some("1.4.0")
        );
        assert_eq!(version_from_redirect(releases), None);
        assert_eq!(version_from_redirect(""), None);
    }

    #[test]
    fn the_installer_folder_drops_the_verbatim_prefix() {
        for (path, ordinary) in [
            (
                r"\\?\C:\Programs\turbofuck\bin",
                r"C:\Programs\turbofuck\bin",
            ),
            (r"\\?\UNC\server\bin", r"\\?\UNC\server\bin"),
            ("/usr/local/bin", "/usr/local/bin"),
        ] {
            assert_eq!(
                without_verbatim_prefix(Path::new(path)),
                Path::new(ordinary)
            );
        }
    }
}
