//! `WebKit`'s helper processes after the window is gone (spec 20 §3.1, test 2).
//!
//! Destroying the web view ends its `WebContent` process, but `WebKit` keeps the GPU and the Networking
//! process of an app alive for as long as the app runs (measured: 17 MB and 6 MB, unchanged after
//! 45 s). They belong to this app alone: launchd lists them in the app's own process domain. With no
//! web view left nothing uses them, so the app asks them to end; `WebKit` starts new ones with the next
//! window, as it does after any helper has gone.

use std::process::Command;

/// Pids of the `WebKit` helpers in the text of `launchctl print pid/<this app>`: lines of the shape
/// `<pid> <status> com.apple.WebKit.<Kind>.<UUID>`. Templates (pid 0) and other services are left out.
fn parse(listing: &str) -> Vec<u32> {
    listing
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let pid = parts.next()?.parse::<u32>().ok()?;
            let _status = parts.next()?;
            let name = parts.next()?;
            (pid > 1 && name.starts_with("com.apple.WebKit.") && parts.next().is_none())
                .then_some(pid)
        })
        .collect()
}

/// The `WebKit` helper processes this app is responsible for right now.
fn running() -> Vec<u32> {
    let domain = format!("pid/{}", std::process::id());
    Command::new("/bin/launchctl")
        .args(["print", &domain])
        .output()
        .map(|o| parse(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

/// Asks every `WebKit` helper of this app to end; returns how many were asked. Only called while no
/// web view exists.
pub fn end_all() -> usize {
    let pids = running();
    if pids.is_empty() {
        return 0;
    }
    let _ = Command::new("/bin/kill")
        .arg("-TERM")
        .args(pids.iter().map(u32::to_string))
        .status();
    pids.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cut from a real listing (macOS 26): the templates, two live helpers, another service.
    const LISTING: &str = "\
pid/33327 = {
	type = pid
	services = {
		       0      - 	com.apple.WebKit.WebContent
		       0      - 	com.apple.WebKit.GPU
		       0      - 	com.apple.WebKit.Networking
		   33384      - 	com.apple.WebKit.Networking.A6DF9B5B-2EDD-44A5-84DD-40205A893FD7
		   33380      - 	com.apple.WebKit.GPU.8D1EBD35-9854-4BB2-829E-DDAA7A4B155D
		   33401      - 	com.apple.hiservices-xpcservice
	}
	unmanaged processes = {
		com.apple.WebKit.WebContent.Development
		       0    M   D   com.apple.WebKit.Networking
	}
}";

    #[test]
    fn finds_exactly_the_live_webkit_helpers() {
        assert_eq!(parse(LISTING), vec![33384, 33380]);
    }

    const NONE: Vec<u32> = Vec::new();

    #[test]
    fn nothing_in_a_listing_without_helpers_or_without_sense() {
        assert_eq!(parse(""), NONE);
        assert_eq!(
            parse("Could not print domain: 113: Could not find specified service"),
            NONE
        );
        assert_eq!(
            parse("\t1 - com.apple.WebKit.GPU.X"),
            NONE,
            "never launchd itself"
        );
        assert_eq!(parse("\t77 - com.example.WebKit.GPU.X"), NONE);
        assert_eq!(parse("\t-5 - com.apple.WebKit.GPU.X"), NONE);
    }
}
