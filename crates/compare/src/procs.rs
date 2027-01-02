//! What the system says of processes: who started whom, how much memory each has, and how long it worked.
//!
//! The memory is the *footprint*, which the Activity Monitor shows too: what a process alone has in memory or pressed
//! together. `top` says it without any right over the process.
//!
//! Chrome's and Breener's processes are all started by their first one. Safari's are started by the system for it, so they
//! are found by their names and by their time: what belongs to Safari or to WebKit, and was not there before Safari was.

use crate::Failed;
use std::collections::{HashMap, HashSet};
use std::process::Command;

#[derive(Clone, Debug)]
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    /// How long it worked, in milliseconds.
    pub worked: f64,
    pub command: String,
}

fn output(program: &str, arguments: &[&str]) -> Result<String, Failed> {
    let out = Command::new(program).args(arguments).output()?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `1:02:03.45`, or less of it, in milliseconds.
fn time(text: &str) -> f64 {
    text.split(':').fold(0.0, |sum, part| sum * 60.0 + part.replace(',', ".").parse().unwrap_or(0.0)) * 1e3
}

pub fn all() -> Result<Vec<Proc>, Failed> {
    Ok(output("/bin/ps", &["-axo", "pid=,ppid=,time=,comm="])?.lines().filter_map(|l| {
        let mut parts = l.split_whitespace();
        let (pid, parent, worked) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, time(parts.next()?));
        Some(Proc { pid, parent, worked, command: parts.collect::<Vec<_>>().join(" ") })
    }).collect())
}

/// The footprints of processes, in MB.
pub fn memory(pids: &[u32]) -> Result<HashMap<u32, f64>, Failed> {
    let want: HashSet<u32> = pids.iter().copied().collect();
    Ok(output("/usr/bin/top", &["-l", "1", "-stats", "pid,mem"])?.lines().filter_map(|l| {
        let (pid, size) = l.split_once(char::is_whitespace)?;
        let pid = pid.trim_end_matches(['*', '+', '-']).parse().ok().filter(|p| want.contains(p))?;
        let size = size.trim().trim_end_matches(['+', '-']);
        let (number, unit) = size.split_at(size.find(|c: char| !c.is_ascii_digit() && c != '.')?);
        let scale = match unit {
            "B" => 1.0 / 1048576.0,
            "K" => 1.0 / 1024.0,
            "M" => 1.0,
            "G" => 1024.0,
            _ => return None,
        };
        Some((pid, number.parse::<f64>().ok()? * scale))
    }).collect())
}

fn is_safari(command: &str) -> bool {
    ["/Safari.app/", "com.apple.WebKit.", "/SafariShared.framework/", "/SafariPlatformSupport", "/SafariFoundation.framework/", "/libexec/Safari", "/com.apple.Safari"].iter().any(|n| command.contains(n))
        && !command.contains("safaridriver")
}

/// All processes of a browser: those that come from FROM, and for Safari those that are its by name and not in BEFORE.
pub fn family(from: &[u32], safari: bool, before: &HashSet<u32>) -> Result<Vec<Proc>, Failed> {
    let all = all()?;
    let mut own: HashSet<u32> = from.iter().copied().collect();
    loop {
        let more: Vec<u32> = all.iter().filter(|p| own.contains(&p.parent) && !own.contains(&p.pid)).map(|p| p.pid).collect();
        if more.is_empty() {
            break;
        }
        own.extend(more);
    }
    Ok(all.into_iter().filter(|p| own.contains(&p.pid) || safari && !before.contains(&p.pid) && is_safari(&p.command)).collect())
}

/// How busy the machine is: how many processes want to run, over the last minute.
pub fn load() -> f64 {
    output("/usr/sbin/sysctl", &["-n", "vm.loadavg"]).ok().and_then(|t| t.split_whitespace().nth(1)?.replace(',', ".").parse().ok()).unwrap_or(0.0)
}
pub fn system() -> String {
    let of = |a: &[&str]| output("/usr/bin/sw_vers", a).unwrap_or_default().trim().to_owned();
    format!("macOS {} ({})", of(&["-productVersion"]), of(&["-buildVersion"]))
}
/// How many processors there are, and how much memory in GB.
pub fn machine() -> String {
    let of = |n: &str| output("/usr/sbin/sysctl", &["-n", n]).unwrap_or_default().trim().to_owned();
    format!("{}, {} processors, {} GB of memory", of("machdep.cpu.brand_string"), of("hw.ncpu"), of("hw.memsize").parse::<u64>().unwrap_or(0) >> 30)
}

/// The size of what is in a folder, or of a file, in MB.
pub fn size(path: &std::path::Path) -> f64 {
    output("/usr/bin/du", &["-skL", &path.to_string_lossy()]).ok().and_then(|t| t.split_whitespace().next()?.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0
}

#[cfg(test)]
mod tests {
    #[test]
    fn times_are_read() {
        assert_eq!(super::time("0:01.50"), 1500.0);
        assert_eq!(super::time("1:00:02.00"), 3602000.0);
    }
}
