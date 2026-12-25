use super::*;

/// The **forwards of a session** — the `LocalForward`, `RemoteForward` and
/// `DynamicForward` lines of the host's own `ssh_config`.
///
/// ## What this is
///
/// The window used to **refuse** a host whose configuration named a forward:
/// the build honours the directives, and a door that starts none of them opens
/// a session **around** a directive the person wrote. The window now starts
/// them — through the **window's own tunnel runtime**, the same runtime the
/// *Tools* tab's panel uses, and the same engine the command line's
/// `emt ssh` runs (the core's `forwards` module over the tunnels'
/// `SshTunnelDriver`). There is no second forwarding engine here.
///
/// ## The three rules
///
/// 1. the forwards are **the session's**: they start with the session and stop
///    with it — a forward that outlived the session that asked for it would be
///    a service nobody owns;
/// 2. a forward that cannot be run is **said** — the strip says why, and the
///    session opens anyway: a broken forward is not a broken session;
/// 3. a bind **outside the loopback** is not started: the panel's own question
///    is asked when a person starts a tunnel by hand, and a configuration file
///    is not the person's answer to it.
impl TerminalApp {
    /// Starts the forwards of a session that has just opened.
    ///
    /// `pane` is the pane the session belongs to: the forwards are **its**
    /// session's, and they stop when it does.
    pub(super) fn start_config_forwards(
        &mut self,
        pane: crate::pane_tree::PaneId,
        directives: Vec<emuterra_sshconf::forwards::ForwardDirective>,
    ) {
        if directives.is_empty() {
            return;
        }
        // The **alias** the forwards ride: the tunnel's driver opens its own
        // connection, and the connection is made to the host's own name — the
        // one the resolution understands.
        let Some(session) = self
            .panes
            .iter()
            .find(|p| p.id == pane)
            .and_then(|p| p.target.as_ref().map(|target| target.name.clone()))
        else {
            return;
        };
        if self.tunnels.is_none() {
            // A window with no tunnel runtime cannot run a forward, and it
            // says so rather than opening a session around the directive.
            self.note = tr!("session.forwards-no-runtime");
            return;
        }
        for directive in directives {
            let forward = match emuterra_core::forwards::parse_directive(&directive) {
                Ok(forward) => forward,
                Err(reason) => {
                    self.note = tr!(
                        "session.forward-not-started",
                        "reason" => &format!("{}: {reason}", directive.sentence())
                    );
                    continue;
                }
            };
            // The **bind** rule — the panel's own rule, so the window and the
            // command line cannot say two different things about one bind. A
            // bind outside the loopback is a service on the network, and the
            // person has to say so; the *Tools* tab asks.
            if let Err(reason) =
                emuterra_core::forwards::check_bind(&forward, &self.settings, false)
            {
                self.note = tr!(
                    "session.forward-not-started",
                    "reason" => &format!("{}: {reason}", forward.source)
                );
                continue;
            }
            let spec = forward.to_spec(&session);
            let Some(worker) = self.tunnels.as_ref() else {
                return;
            };
            worker.send(TunnelCommand::AddForward {
                spec,
                owner: pane.0,
            });
        }
    }

    /// Stops the forwards of a session that ended — the session's channel
    /// closed, or its pane was closed.
    ///
    /// The forwards are the session's, and a session that is gone takes them
    /// with it.
    pub(super) fn stop_config_forwards(&mut self, pane: crate::pane_tree::PaneId) {
        let ids = self
            .panes
            .iter_mut()
            .find(|p| p.id == pane)
            .map(|p| std::mem::take(&mut p.forward_tunnels))
            .unwrap_or_default();
        if ids.is_empty() {
            return;
        }
        let Some(worker) = self.tunnels.as_ref() else {
            return;
        };
        for id in ids {
            // **Remove** stops the tunnel first (the listener closes), so the
            // forward is gone from the panel as well as from the network.
            worker.send(TunnelCommand::Remove(id));
        }
    }

    /// What the runtime said about a session's forward.
    ///
    /// The tunnel's **id** goes on the pane it belongs to — the pane is what
    /// stops it — and a failure is **said** on the strip: the session stays
    /// open, and the reason is not lost.
    pub(super) fn say_config_forward(
        &mut self,
        owner: u64,
        id: emuterra_tunnels::TunnelId,
        error: Option<String>,
    ) {
        if let Some(reason) = error {
            self.note = tr!("session.forward-not-started", "reason" => &reason);
            return;
        }
        let pane = self.panes.iter_mut().find(|p| p.id.0 == owner);
        match pane {
            Some(pane) => pane.forward_tunnels.push(id),
            None => {
                // The pane is gone and the forward outlived it: it stops.
                if let Some(worker) = self.tunnels.as_ref() {
                    worker.send(TunnelCommand::Remove(id));
                }
            }
        }
    }
}
