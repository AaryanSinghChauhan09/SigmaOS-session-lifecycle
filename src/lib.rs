#![forbid(unsafe_code)]
//! SigmaOS-session-lifecycle — loginctl session state machine.
//!
//! Parses `loginctl list-sessions`/`show-session` output, models
//! session states (online/closing/closing/removed), and detects
//! stale/lingering sessions.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SessionState {
    Online,
    Closing,
    Closed,
    Removed,
    Unknown,
}

impl SessionState {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "online" => Self::Online,
            "closing" => Self::Closing,
            "closed" => Self::Closed,
            "removed" => Self::Removed,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    pub uid: u32,
    pub user: String,
    pub seat: Option<String>,
    pub tty: Option<String>,
    pub state: SessionState,
    pub service: Option<String>,
    pub leader: Option<u32>,
    pub type_: Option<String>,
    pub class: Option<String>,
    pub desktop: Option<String>,
    pub remote: Option<String>,
    pub active: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            id: String::new(),
            uid: 0,
            user: String::new(),
            seat: None,
            tty: None,
            state: SessionState::Unknown,
            service: None,
            leader: None,
            type_: None,
            class: None,
            desktop: None,
            remote: None,
            active: false,
        }
    }
}

/// Parse `loginctl show-session <id> -p ...` KEY=VALUE output.
pub fn parse_show(text: &str) -> Session {
    let mut s = Session::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k {
            "Id" => s.id = v.to_string(),
            "Uid" => s.uid = v.parse().unwrap_or(0),
            "Name" => s.user = v.to_string(),
            "Seat" => s.seat = opt(v),
            "TTY" => s.tty = opt(v),
            "State" => s.state = SessionState::parse(v),
            "Service" => s.service = opt(v),
            "Leader" => s.leader = v.parse().ok(),
            "Type" => s.type_ = opt(v),
            "Class" => s.class = opt(v),
            "Desktop" => s.desktop = opt(v),
            "Remote" => s.remote = opt(v),
            "Active" => s.active = v == "yes",
            _ => {}
        }
    }
    s
}

fn opt(v: &str) -> Option<String> {
    if v.is_empty() {
        None
    } else {
        Some(v.to_string())
    }
}

/// Parse `loginctl list-sessions --no-legend` columns:
/// SESSION UID USER SEAT TTY
pub fn parse_list(text: &str) -> Vec<(String, u32, String)> {
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 3 {
                return None;
            }
            Some((
                f[0].to_string(),
                f[1].parse().unwrap_or(0),
                f[2].to_string(),
            ))
        })
        .collect()
}

/// Lifecycle transitions: valid next states.
pub fn can_transition(from: SessionState, to: SessionState) -> bool {
    use SessionState::*;
    matches!(
        (from, to),
        (Online, Closing)
            | (Online, Closed)
            | (Online, Removed)
            | (Closing, Closed)
            | (Closing, Removed)
            | (Closed, Removed)
    )
}

/// Stale sessions: Online for longer than `max_age_secs` (caller
/// supplies age map since loginctl doesn't expose it directly).
pub fn stale(sessions: &[Session], ages: &BTreeMap<String, u64>, max_age: u64) -> Vec<String> {
    sessions
        .iter()
        .filter(|s| s.state == SessionState::Online)
        .filter(|s| ages.get(&s.id).copied().unwrap_or(0) > max_age)
        .map(|s| s.id.clone())
        .collect()
}

/// Terminate-session plan (loginctl terminate-session).
pub fn terminate_argv(session_id: &str) -> Vec<String> {
    vec![
        "loginctl".into(),
        "terminate-session".into(),
        session_id.into(),
    ]
}

/// Kill-session plan (SIGKILL to leader).
pub fn kill_argv(leader_pid: u32) -> Vec<String> {
    vec!["kill".into(), "-KILL".into(), leader_pid.to_string()]
}

/// Run `loginctl list-sessions --no-legend`.
pub fn list_sessions() -> Result<Vec<(String, u32, String)>, String> {
    let out = std::process::Command::new("loginctl")
        .args(["list-sessions", "--no-legend"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("loginctl failed".into());
    }
    Ok(parse_list(&String::from_utf8_lossy(&out.stdout)))
}

/// Run `loginctl show-session <id>`.
pub fn show_session(id: &str) -> Result<Session, String> {
    let out = std::process::Command::new("loginctl")
        .args(["show-session", id])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("show-session {id} failed"));
    }
    Ok(parse_show(&String::from_utf8_lossy(&out.stdout)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_show_session() {
        let t = "Id=3\nUid=1000\nName=alice\nSeat=seat0\nTTY=tty2\n\
                 State=online\nService=sshd\nLeader=1234\nType=tty\n\
                 Class=user\nDesktop=\nRemote=yes\nActive=yes\n";
        let s = parse_show(t);
        assert_eq!(s.id, "3");
        assert_eq!(s.user, "alice");
        assert_eq!(s.state, SessionState::Online);
        assert!(s.active);
        assert_eq!(s.leader, Some(1234));
        assert!(s.desktop.is_none());
        assert_eq!(s.remote.as_deref(), Some("yes"));
    }

    #[test]
    fn parse_list_sessions() {
        let t = "3 1000 alice seat0 tty2\n4 0 root - -\n";
        let v = parse_list(t);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].0, "3");
        assert_eq!(v[1].1, 0);
    }

    #[test]
    fn transitions() {
        assert!(can_transition(SessionState::Online, SessionState::Closing));
        assert!(can_transition(SessionState::Closing, SessionState::Removed));
        assert!(!can_transition(SessionState::Removed, SessionState::Online));
        assert!(!can_transition(SessionState::Closed, SessionState::Online));
    }

    #[test]
    fn stale_detection() {
        let s = Session {
            id: "1".into(),
            state: SessionState::Online,
            ..Default::default()
        };
        let mut ages = BTreeMap::new();
        ages.insert("1".to_string(), 9999u64);
        assert_eq!(stale(&[s], &ages, 3600), vec!["1".to_string()]);
    }
}
