//! How the owner's own programs come to the page of a box's workbench, which answers nobody else (decision 0127): the terminal
//! on the screen shows the box's key, and a browser is sent there with a ticket that is good once.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use bramble_native_host::WorkbenchKey;
use bramble_owner::PageKey;
use screens::WORKBENCH;

/// Where the workbench of the box in `dir` answers on this computer since its last start: the port, the host it is asked for by,
/// and the box's key. The key is in memory alone and shown to nobody but that port.
pub fn terminal(dir: &Path) -> Option<(u16, String, String)> {
    let its = WorkbenchKey::read(dir)?;
    let port = its.port?;
    Some((port, format!("{WORKBENCH}.localhost:{port}"), its.key))
}

/// `address` as a browser is to be given it: with a ticket, if it is of the workbench of the box in `dir`. What comes back is
/// said to nobody but the browser.
pub fn for_a_browser(dir: &Path, address: &str) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |at| u64::try_from(at.as_millis()).unwrap_or(u64::MAX));
    let ticketed = || {
        let its = WorkbenchKey::read(dir)?;
        let ports = [its.opened_at, its.port];
        if !ports.into_iter().flatten().any(|port| is_at(address, port)) {
            return None;
        }
        Some(PageKey::decode(&its.key)?.address(address, now))
    };
    ticketed().unwrap_or_else(|| address.to_owned())
}

/// Whether this address is of the workbench at this port of the machine, and nobody else's.
fn is_at(address: &str, port: u16) -> bool {
    let rest = address.strip_prefix(&*format!("http://{WORKBENCH}.localhost:{port}"));
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_goes_to_the_workbench_alone() {
        let dir = std::env::temp_dir().join(format!("bramble-entry-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let key = "4b".repeat(32);
        std::fs::write(dir.join("workbench-key"), format!("{key}\n80\n47080\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let own = std::fs::Permissions::from_mode(0o600);
            std::fs::set_permissions(dir.join("workbench-key"), own).unwrap();
        }
        let host = "workbench.localhost:47080".to_owned();
        assert_eq!(terminal(&dir), Some((47080, host, key.clone())));
        for its in [
            "http://workbench.localhost:47080/apps/a?b=c#d",
            "http://workbench.localhost:80",
        ] {
            let with = for_a_browser(&dir, its);
            assert!(with.contains("ticket=") && !with.contains(&key), "{with}");
        }
        for other in [
            "http://workbench.localhost:470801/",
            "http://workbench.localhost:47080@elsewhere.example/",
            "http://workbench.localhost.example:47080/",
            "https://workbench.localhost:47080/",
            "http://lab.localhost:47080/",
        ] {
            assert_eq!(for_a_browser(&dir, other), other);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
