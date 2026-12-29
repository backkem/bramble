//! `brambled ctl <box dir> workbench address`: the address by which the box's owner opens its workbench in a browser
//! (decision 0127). The box answers there only who shows what its key makes, and the key is in a file that its owner reads.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use bramble_native_host::WorkbenchKey;
use bramble_owner::PageKey;

/// Prints the address, with a ticket that goes once.
pub(crate) fn address(dir: &str) -> Result<(), String> {
    println!("{}", of(Path::new(dir))?);
    Ok(())
}

fn of(dir: &Path) -> Result<String, String> {
    let shown = dir.display();
    let its = WorkbenchKey::read(dir).ok_or(format!(
        "{shown}: no box here that has had a workbench, or its workbench-key is not yours alone to read"
    ))?;
    let port = its.opened_at.ok_or(format!(
        "{shown}: the box opened no port for its pages: start it with --localhost <port>"
    ))?;
    let key =
        PageKey::decode(&its.key).ok_or(format!("{shown}: its workbench-key holds no key"))?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_err(|_| "this machine's clock is before 1970")?;
    let now = u64::try_from(now.as_millis()).unwrap_or(u64::MAX);
    let page = format!("http://workbench.localhost:{port}/");
    Ok(key.address(&page, now))
}

/// What a box that has a workbench says at its start: how its owner opens it, and nothing that opens it.
pub(crate) fn line(dir: &Path) -> String {
    format!(
        "host workbench opens by the address that this prints: brambled ctl {} workbench address",
        dir.display()
    )
}
