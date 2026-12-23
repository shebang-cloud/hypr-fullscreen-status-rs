use std::{
    env,
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::Arc,
};

use serde::{de::DeserializeOwned, Deserialize};

use crate::{args::Args, prelude::*};

/// Only the monitor fields this tool needs.
///
/// `hyprland::data::{Monitors, Workspaces}` can't be used: Hyprland 0.57 omits `id` for
/// special workspaces, and the crate (up to 0.4.0-beta.3) fails the whole query with
/// "missing field `id`".
#[derive(Deserialize)]
struct MonitorBasic {
    name: String,
    #[serde(rename = "activeWorkspace")]
    active_workspace: WorkspaceRef,
}

#[derive(Deserialize)]
struct WorkspaceRef {
    id: i32,
}

/// Only the workspace fields this tool needs.
#[derive(Deserialize)]
struct WorkspaceState {
    /// Missing for special workspaces since Hyprland 0.57.
    id: Option<i32>,
    #[serde(rename = "hasfullscreen")]
    fullscreen: bool,
    windows: u16,
}

/// Send a JSON query straight to Hyprland's command socket.
fn request<T: DeserializeOwned>(command: &str) -> Result<T> {
    let runtime = env::var("XDG_RUNTIME_DIR").map_err(|_| Error::MissingEnv("XDG_RUNTIME_DIR"))?;
    let signature = env::var("HYPRLAND_INSTANCE_SIGNATURE")
        .map_err(|_| Error::MissingEnv("HYPRLAND_INSTANCE_SIGNATURE"))?;
    let path: PathBuf = [runtime.as_str(), "hypr", signature.as_str(), ".socket.sock"]
        .iter()
        .collect();

    let mut stream = UnixStream::connect(path)?;
    stream.write_all(command.as_bytes())?;
    let mut json = String::new();
    stream.read_to_string(&mut json)?;
    Ok(serde_json::from_str(&json)?)
}

/// Query a monitor fullscreen status.
/// The status is retrieved from the active workspace in this monitor.
///
/// # Errors
/// Propagate any `HyprError`
pub fn monitor_fullscreen_status(args: &Args) -> Result<String> {
    let name = &args.monitor_name;
    let monitors: Vec<MonitorBasic> = request("j/monitors")?;
    let monitor = monitors
        .iter()
        .find(|mon| mon.name == **name)
        .ok_or_else(|| {
            let names: Arc<[String]> = monitors.iter().map(|each| each.name.clone()).collect();
            Error::DataNotFoundIn{data: format!("monitor.name = {name}"), values: names}
        })?;

    match workspace_fullscreen_status(monitor.active_workspace.id) {
        Ok(status) => Ok(args.formatter.format(&status)),
        Err(err) => Err(err),
    }
}

/// Query the fullscreen status of a workspace.
///
/// # Errors
/// Propagate any `HyprError`
fn workspace_fullscreen_status(workspace_id: i32) -> Result<Status> {
    let workspaces: Vec<WorkspaceState> = request("j/workspaces")?;
    let workspace = workspaces
        .iter()
        .find(|ws| ws.id == Some(workspace_id))
        .ok_or_else(|| Error::DataNotFound(format!("workspace.id = {workspace_id}")))?;

    Ok(Status {
        is_fullscreen: workspace.fullscreen,
        window_count: workspace.windows,
    })
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn special_workspace_without_id_does_not_break_the_list() -> Result<()> {
        let json = r#"[
            {"id": 1, "name": "1", "windows": 2, "hasfullscreen": true},
            {"name": "special:magic", "type": "special", "windows": 1, "hasfullscreen": false}
        ]"#;
        let workspaces: Vec<WorkspaceState> = serde_json::from_str(json)?;
        assert_eq!(workspaces[0].id, Some(1));
        assert!(workspaces[0].fullscreen);
        assert_eq!(workspaces[1].id, None);
        Ok(())
    }
}
