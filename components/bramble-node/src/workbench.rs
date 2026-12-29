//! The box's workbench, as its node sees it (decision 0096): a device the box's owner brings to
//! work at, on the system segment. What it may do is the access core's to say; here is only how
//! the core is told of it and asked.
//!
//! - **It stands for the service `workbench`** of scope `system`, at its two addresses on the
//!   segment. The node says so to its core, with the local grants of a workbench: `connect` on the
//!   Internet (the kind `internet`: public addresses, nothing of the networks the machine is on),
//!   and its page to whoever its owner opens it for at the box's machine (`invoke`, through the loopback alone,
//!   and with what the box's key for it makes: decision 0127).
//! - **A tunnel of its** (`forward`) is to an address, never to a name: the device looks a name up
//!   first, and the address the core is asked about is the one the edge device connects to. It
//!   lasts as long as the core says yes: it is asked about before it opens, and again each time the
//!   yes it has runs out ([`Fact::Lasts`], ten seconds).
//! - **Its page** (`ingress`) is asked about as an app's at the loopback's listener is.
//! - **A device beside it** (section 5) stands for a service of its own, named by its owner, at its
//!   addresses. The workbench has a local grant to `connect` to that service, which is one port of the
//!   device: a tunnel to that address and port is asked about as the service, for as long as it lasts, and
//!   the node connects there itself. The device has no grant at all.
//! - **The store** (decision 0104): a local grant to `connect` to it, asked about at each connection.
//!   What it may do there is its app grant's to say (`made`), and nothing without one.
//! - **Shut** (section 7): the node tells its core of a workbench without any grant to `connect`, until its
//!   owner opens it again. What it has open ends when the yes it has runs out; its page stays.
//! - **Everything else it sends its node** (the visitors' listeners, the out side's
//!   requests and its endpoints) is asked about too, as `connect`, before a byte is read or
//!   answered: no grant names it, so the core refuses it. So is all that a device beside it sends.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use bramble_access::hook::{
    Ask, Core, Fact, Instance, InstanceName, Limits, LocalGrants, Millis, Named, NamedId, Opener,
    PageKey, Point, Port, Refusal,
};

/// The service it stands for, and the name its page is opened under at the machine
/// (`workbench.localhost`).
pub const SERVICE: &str = "workbench";
/// Its addresses on the system segment, as `bramble-box` gives them.
pub const DEVICE: Ipv4Addr = Ipv4Addr::new(169, 254, 1, 6);
/// See [`DEVICE`].
pub const DEVICE_LINK_LOCAL: Ipv6Addr = Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 6);
/// The port its page is served at, to this node.
pub const PAGE_PORT: u16 = 80;
/// The scope of what is the box's own.
const SYSTEM: &str = "system";
/// The kind of the public addresses outside the mesh.
const INTERNET: &str = "internet";
/// The kind of what the box and its devices serve.
const KIND: &str = "service";
/// What the service of a device beside the workbench is called, before the name its owner gave: so none
/// is ever one of the box's own. Its role in the box's fabric is called the same.
const BESIDE: &str = "beside-";
/// The node's own services, as the core is asked about them.
pub(crate) const STORE: &str = "store";
/// See [`STORE`]: the visitors' listeners.
pub(crate) const INGRESS: &str = "ingress";
/// See [`STORE`]: the out side's requests and endpoints.
pub(crate) const OUT_SIDE: &str = "out-side";

/// A device beside the workbench: its service, where that is, and its other address.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Beside {
    service: String,
    at: SocketAddr,
    link_local: IpAddr,
}

impl Beside {
    /// `<name> <address>:<port> <link-local address>`, as `bramble-box` writes it.
    fn parse(text: &str) -> Result<Beside, String> {
        let mut words = text.split(' ');
        let read = (|| {
            let service = format!("{BESIDE}{}", words.next()?);
            InstanceName::new(&service)?;
            Some(Beside {
                service,
                at: words.next()?.parse().ok()?,
                link_local: words.next()?.parse().ok()?,
            })
        })();
        (read.filter(|_| words.next().is_none()))
            .ok_or_else(|| format!("{text:?} is no name, address:port and address"))
    }
}

/// The box's workbench, and the devices beside it: what the node tells its core of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workbench {
    /// Its page to who is at the box's machine, and nothing else.
    page: LocalGrants,
    /// The page, and what it may connect to.
    open: LocalGrants,
    shut: bool,
    beside: Vec<Beside>,
    /// The networks the machine is on, if its host said.
    networks: Option<Vec<(IpAddr, u8)>>,
    /// How far its host is with making its code ready, if that is the host's to say.
    making: Option<Making>,
}

/// See [`Workbench::making`].
#[derive(Clone, Debug, PartialEq, Eq)]
enum Making {
    /// So many of all the parts of its code are ready.
    Parts(u32, u32),
    /// All of them, since this time in ms: the device was started then.
    Ready(u64),
    /// It is not there, and why.
    Failed(String),
}

/// How long after its start the workbench's page asks again by itself, in ms.
const STARTS: u64 = 120_000;

impl Workbench {
    /// The workbench of a box on a machine that is on `networks` (`<address>/<length>,...`), with
    /// the devices `beside` it (`<name> <address>:<port> <link-local address>,...`), its page opened by `key`,
    /// which is handed out `by` one of two; or why not.
    pub fn new(
        networks: Option<&str>,
        beside: Option<&str>,
        key: PageKey,
        by: Opener,
    ) -> Result<Workbench, String> {
        let beside = beside
            .into_iter()
            .flat_map(|all| all.split(','))
            .map(Beside::parse)
            .collect::<Result<Vec<_>, _>>()?;
        let prefix = |text: &str| {
            let (ip, len) = text.split_once('/')?;
            Some((ip.parse().ok()?, len.parse().ok()?))
        };
        let networks = networks
            .map(|all| {
                all.split(',')
                    .filter(|t| !t.is_empty())
                    .map(|t| prefix(t).ok_or_else(|| format!("{t:?} is no address/length")))
                    .collect()
            })
            .transpose()?;
        let mut page = LocalGrants::new();
        page.at_this_machine(SERVICE, key, by)
            .map_err(|e| e.to_string())?;
        let mut open = page.clone();
        let internet = named(INTERNET, "*");
        open.grant(SYSTEM, SERVICE, &["connect"], &internet, Limits::default())
            .map_err(|e| e.to_string())?;
        let store = std::iter::once(STORE);
        for service in store.chain(beside.iter().map(|b| b.service.as_str())) {
            let its = named(KIND, service);
            open.grant(SYSTEM, SERVICE, &["connect"], &its, Limits::default())
                .map_err(|e| e.to_string())?;
        }
        Ok(Workbench {
            page,
            open,
            shut: false,
            beside,
            networks,
            making: None,
        })
    }

    /// Its code, and that of the devices beside it, is made ready by the box's host while this node runs.
    pub(crate) fn is_made_by_its_host(&mut self) {
        self.making = Some(Making::Parts(0, 0));
    }

    /// The roles to start at the box's boot: all, unless the host makes them first.
    pub(crate) fn at_boot(&self) -> impl Iterator<Item = String> {
        let roles = self.devices().filter(|_| self.making.is_none());
        roles.map(|(role, _)| role.to_owned())
    }

    /// What the host types of a device it makes ready, at `now` in ms: `making <role> <done> <all>`, `making <role>
    /// ready`, `making <role> failed <why>`. The role, if it is to be started now; or what is wrong with the line.
    pub(crate) fn making(&mut self, words: &[&str], now: u64) -> Result<Option<String>, String> {
        const EXPECTED: &str = "making: expected a device its host makes, then `<done> <all>`, `ready` or `failed <why>`";
        let (role, making) = match *words {
            [_, role, "ready"] => (role, Making::Ready(now)),
            [_, role, "failed", ref why @ ..] => (role, Making::Failed(why.join(" "))),
            [_, role, done, all] => match (done.parse(), all.parse()) {
                (Ok(done), Ok(all)) => (role, Making::Parts(done, all)),
                _ => return Err(EXPECTED.to_owned()),
            },
            _ => return Err(EXPECTED.to_owned()),
        };
        if self.making.is_none() || !self.devices().any(|(service, _)| service == role) {
            return Err(EXPECTED.to_owned());
        }
        let starts = matches!(making, Making::Ready(_)).then(|| role.to_owned());
        if role == SERVICE {
            self.making = Some(making);
        }
        Ok(starts)
    }

    /// What its page says while the device is not to be asked yet.
    pub(crate) fn not_yet(&self) -> Option<String> {
        let words = match self.making.as_ref()? {
            Making::Ready(_) => return None,
            Making::Parts(_, 0) => "The workbench is being made ready.".to_owned(),
            Making::Parts(done, all) => {
                format!("The workbench is being made ready: {done} of {all} parts.")
            }
            Making::Failed(why) => {
                return Some(format!("The box runs without its workbench: {why}"));
            }
        };
        Some(format!("{words} This page opens it by itself."))
    }

    /// Whether its page asks again by itself, at `now` in ms: it is being made ready, or was started only now.
    pub(crate) fn asks_again(&self, now: u64) -> bool {
        match self.making {
            Some(Making::Parts(..)) => true,
            Some(Making::Ready(at)) => now.saturating_sub(at) < STARTS,
            Some(Making::Failed(_)) | None => false,
        }
    }

    /// Asks `core` at `wall` whether the device at `from`, the workbench or one beside it, may have
    /// a tunnel to `to` (`<address>:<port>`): to the service of the device beside it that is there,
    /// or to that address of the Internet.
    pub(crate) fn may_dial(
        &self,
        core: Option<&mut Core>,
        wall: Millis,
        from: IpAddr,
        to: &str,
    ) -> Said {
        if let Some(b) = self.beside.iter().find(|b| b.at.to_string() == to) {
            return ask(core, wall, from, KIND, &b.service, None);
        }
        let networks = self.networks.as_deref().map(Fact::Networks);
        ask(core, wall, from, INTERNET, to, networks)
    }

    /// Where the node itself connects for a tunnel to `to` (`<address>:<port>`): to a device beside
    /// the workbench. `None`: the edge device does.
    pub(crate) fn beside(&self, to: &str) -> Option<SocketAddr> {
        let all = self.beside.iter().map(|b| b.at);
        all.into_iter().find(|at| at.to_string() == to)
    }

    /// The workbench and each device beside it: its service and its addresses.
    fn devices(&self) -> impl Iterator<Item = (&str, [IpAddr; 2])> {
        let own = (SERVICE, [DEVICE.into(), DEVICE_LINK_LOCAL.into()]);
        let beside = self.beside.iter();
        std::iter::once(own).chain(beside.map(|b| (b.service.as_str(), [b.at.ip(), b.link_local])))
    }

    /// Tells `core` of them, if that core has not been told: a box has a new one in each mesh.
    pub(crate) fn state(&self, core: &mut Core, random: &mut dyn FnMut(&mut [u8])) {
        for (service, at) in self.devices() {
            let Some(instance) = InstanceName::new(service)
                .filter(|n| !core.runs(n))
                .and_then(|n| Instance::new(n, SYSTEM, service))
            else {
                continue;
            };
            let mut secret = [0; 32];
            random(&mut secret);
            // Its key is not handed on: such a device signs nothing.
            core.started(
                at.into_iter()
                    .fold(instance, |i, ip| i.at(Port::Address(ip))),
                secret,
            );
            if service == SERVICE {
                core.local_grants(self.grants().clone());
            }
        }
    }

    /// What its node tells the core now.
    fn grants(&self) -> &LocalGrants {
        if self.shut { &self.page } else { &self.open }
    }

    /// `workbench shut` and `workbench open`, the owner's; `core` is told if it was told of the workbench before.
    pub(crate) fn set_shut(&mut self, shut: bool, core: Option<&mut Core>) {
        self.shut = shut;
        let told = |core: &&mut Core| InstanceName::new(SERVICE).is_some_and(|n| core.runs(&n));
        if let Some(core) = core.filter(told) {
            core.local_grants(self.grants().clone());
        }
    }

    /// Whether its owner shut it.
    pub(crate) fn is_shut(&self) -> bool {
        self.shut
    }

    /// The service of the device at `ip`, if it is the workbench or one beside it.
    pub fn service_at(&self, ip: IpAddr) -> Option<&str> {
        self.devices()
            .find(|(_, at)| at.contains(&ip))
            .map(|(service, _)| service)
    }

    /// Where the node reaches its page.
    pub fn page() -> SocketAddr {
        SocketAddr::new(DEVICE.into(), PAGE_PORT)
    }
}

/// `id`, of `kind` in the box's own scope.
pub(crate) fn named<'a>(kind: &'a str, id: &'a str) -> Named<'a> {
    Named {
        scope: Some(SYSTEM),
        kind,
        id: NamedId::Text(id),
        subresource: None,
    }
}

/// What the core said to one question: its line, and for a yes how long it lasts from now, in ms;
/// for a no its status and words.
pub(crate) struct Said {
    pub(crate) line: Option<String>,
    pub(crate) yes: Result<Millis, (u16, String)>,
}

/// Asks `core` at `wall` whether the device at `from`, the workbench or one beside it, may
/// `connect` to the `id` of `kind`, for a thing that lasts.
pub(crate) fn may_connect(
    core: Option<&mut Core>,
    wall: Millis,
    from: IpAddr,
    kind: &str,
    id: &str,
) -> Said {
    ask(core, wall, from, kind, id, None)
}

fn ask(
    core: Option<&mut Core>,
    wall: Millis,
    from: IpAddr,
    kind: &str,
    id: &str,
    networks: Option<Fact<'_>>,
) -> Said {
    let Some(core) = core else {
        return Said {
            line: None,
            yes: Err((503, "this box is in no mesh".to_owned())),
        };
    };
    let resource = named(kind, id);
    let mut facts = vec![Fact::Port(Port::Address(from)), Fact::Lasts];
    facts.extend(networks);
    let answer = core.ask(
        wall,
        &Ask {
            point: Point::ConnectOut,
            evidence: &[],
            handed: None,
            action: "connect",
            resource,
            facts: &facts,
        },
    );
    let line = answer.line().map(str::to_owned);
    let refused = |r: Refusal| (r.status(), r.words().to_owned());
    let yes = answer
        .permit()
        .and_then(|p| p.spend("connect", &resource, wall))
        .map_err(refused)
        // A yes for what lasts says until when; one that does not is good for this instant.
        .map(|spent| spent.until().unwrap_or(wall).saturating_sub(wall));
    Said { line, yes }
}

#[cfg(test)]
pub(crate) mod tests {
    use bramble_access::hook::{Addresses, Issuer, Sign, record_id, seed};
    use bramble_keys::SecretKey;

    use super::*;

    struct Signer(SecretKey);

    impl Sign for Signer {
        fn public(&self) -> [u8; 32] {
            *self.0.node_id().as_bytes()
        }
        fn sign(&self, to_be_signed: &[u8]) -> [u8; 64] {
            self.0.sign_record(to_be_signed)
        }
    }

    /// A workbench with a device beside it, `builder`.
    pub(crate) fn bench() -> Workbench {
        let beside = "builder 169.254.1.16:8080 fe80::10";
        Workbench::new(Some(""), Some(beside), key(), Opener::Command).unwrap()
    }

    /// What its page opens by.
    pub(crate) fn key() -> PageKey {
        PageKey::new([0x4b; 32])
    }

    /// The core of a box that is a member of its owner's mesh at `wall`, told of its workbench.
    pub(crate) fn core(wall: Millis) -> Core {
        let (owner, node) = ([2; 32], [1; 32]);
        let owner = Signer(SecretKey::from_bytes(&owner));
        let node = SecretKey::from_bytes(&node);
        let (mesh, seed) = seed(&owner, [7; 32]);
        let id = record_id(mesh, &seed).unwrap();
        let member =
            Issuer::owner(mesh, &owner).membership(*node.node_id().as_bytes(), None, &[id]);
        let mut core = Core::new(mesh, Box::new(Signer(node)), Addresses::default(), wall);
        for record in [seed, member] {
            core.insert(&record).unwrap();
        }
        bench().state(&mut core, &mut |b| b.fill(9));
        core
    }

    /// Made by its host, nothing starts at the boot; each device when it is ready, and the page says how far it is.
    #[test]
    fn its_host_makes_it_and_the_devices_beside_it() {
        let mut one = bench();
        assert_eq!(
            one.at_boot().collect::<Vec<_>>(),
            ["workbench", "beside-builder"]
        );
        assert_eq!(one.not_yet(), None);
        assert!(one.making(&["making", "workbench", "ready"], 5).is_err());
        one.is_made_by_its_host();
        assert_eq!(one.at_boot().count(), 0);
        let says = |one: &Workbench| one.not_yet().unwrap();
        assert!(says(&one).contains("made ready. "));
        for bad in [
            "making",
            "making workbench",
            "making router ready",
            "making workbench a 3",
        ] {
            let words: Vec<_> = bad.split(' ').collect();
            assert!(one.making(&words, 5).is_err(), "{bad}");
        }
        let mut take = |line: &str| {
            let words: Vec<_> = line.split(' ').collect();
            let starts = one.making(&words, 5).unwrap();
            (starts, one.not_yet(), one.asks_again(6))
        };
        let (starts, says, again) = take("making workbench 3 17");
        assert!(starts.is_none() && again);
        assert!(says.is_some_and(|says| says.contains(": 3 of 17 parts. ")));
        let (starts, says, _) = take("making beside-builder ready");
        assert_eq!(starts.as_deref(), Some("beside-builder"));
        assert!(says.is_some_and(|says| says.contains("3 of 17")));
        let (starts, says, again) = take("making workbench failed it is another");
        assert!(starts.is_none() && !again);
        assert!(says.is_some_and(|says| says.ends_with(": it is another")));
        let ready = take("making workbench ready");
        assert_eq!(ready, (Some("workbench".to_owned()), None, true));
        assert!(!one.asks_again(5 + STARTS));
    }

    /// The Internet and nothing else, from its own addresses; the core is told of it once.
    #[test]
    fn the_internet_and_not_the_lan() {
        for bad in ["10.0.0.1", "a/8", "10.0.0.0/x"] {
            assert!(
                Workbench::new(Some(bad), None, key(), Opener::Command).is_err(),
                "{bad}"
            );
        }
        const NOW: Millis = 1_000_000;
        let mut core = core(NOW);
        let bench = Workbench::new(
            Some("192.168.1.7/24,2606:4700:aa::7/64"),
            None,
            key(),
            Opener::Command,
        )
        .unwrap();
        let mut dial =
            |from: &str, to: &str| bench.may_dial(Some(&mut core), NOW, from.parse().unwrap(), to);
        for from in ["169.254.1.6", "fe80::6"] {
            for to in ["8.8.8.8:22", "[2606:4700::1111]:443"] {
                let said = dial(from, to);
                assert_eq!(said.yes, Ok(10_000), "{from} {to}");
                let line = said.line.unwrap();
                assert!(line.starts_with("access yes point=connect-out"), "{line}");
            }
        }
        for (from, to, words) in [
            ("169.254.1.6", "192.168.1.1:80", "a private address"),
            ("169.254.1.6", "[2606:4700:aa::1]:80", "this machine is on"),
            // What stands for the machine's own loopback inside a box that may reach it.
            ("169.254.1.6", "198.51.100.1:80", "a documentation address"),
            ("169.254.1.6", "api.example:443", "no address and port"),
            ("169.254.1.5", "8.8.8.8:22", "no grant lets it"),
        ] {
            let (status, why) = dial(from, to).yes.unwrap_err();
            assert_eq!(status, 403, "{from} {to}");
            assert!(why.contains(words), "{why}");
        }
        for (kind, id) in [("destination", "tunnel:8.8.8.8:22"), (KIND, INGRESS)] {
            let said = may_connect(Some(&mut core), NOW, DEVICE.into(), kind, id);
            assert_eq!(said.yes.unwrap_err().0, 403, "{id}");
        }
        assert_eq!(
            may_connect(None, 0, DEVICE.into(), "service", "store").yes,
            Err((503, "this box is in no mesh".to_owned()))
        );
        for (from, yes) in [
            ("169.254.1.6", true),
            ("fe80::6", true),
            ("169.254.1.5", false),
        ] {
            let said = may_connect(Some(&mut core), NOW, from.parse().unwrap(), KIND, STORE);
            assert_eq!(said.yes.is_ok(), yes, "{from}");
        }
        let mut asked = 0;
        bench.state(&mut core, &mut |_| asked += 1);
        assert_eq!(asked, 0, "told already");
    }

    /// The workbench reaches the one port of a device beside it, and nothing else reaches it; the
    /// device reaches nothing, not itself through the node either.
    #[test]
    fn one_port_of_the_device_beside_it() {
        for bad in [
            "builder 169.254.1.16:8080",
            "builder 169.254.1.16 fe80::10",
            "builder 169.254.1.16:8080 fe80::10 more",
            "Builder 169.254.1.16:8080 fe80::10",
            "",
        ] {
            assert!(
                Workbench::new(None, Some(bad), key(), Opener::Command).is_err(),
                "{bad:?}"
            );
        }
        const NOW: Millis = 1_000_000;
        let (mut core, bench) = (core(NOW), bench());
        let port = "169.254.1.16:8080";
        assert_eq!(bench.beside(port), port.parse().ok());
        assert_eq!(bench.beside("169.254.1.16:80"), None);
        assert_eq!(bench.beside("8.8.8.8:8080"), None);
        let mut dial =
            |from: &str, to: &str| bench.may_dial(Some(&mut core), NOW, from.parse().unwrap(), to);
        let said = dial("169.254.1.6", port);
        assert_eq!(said.yes, Ok(10_000));
        let line = said.line.unwrap();
        assert!(
            line.contains("resource=system/service/beside-builder"),
            "{line}"
        );
        for (from, to, words) in [
            ("169.254.1.6", "169.254.1.16:80", "a link-local address"),
            ("169.254.1.6", "[fe80::10]:8080", "a link-local address"),
            ("169.254.1.3", port, "no grant lets it"),
            ("169.254.1.16", port, "no grant lets it"),
            ("169.254.1.16", "8.8.8.8:443", "no grant lets it"),
            ("fe80::10", "8.8.8.8:443", "no grant lets it"),
            ("169.254.1.16", "169.254.1.6:80", "a link-local address"),
        ] {
            let (status, why) = dial(from, to).yes.unwrap_err();
            assert_eq!(status, 403, "{from} {to}");
            assert!(why.contains(words), "{from} {to}: {why}");
        }
        for service in [STORE, INGRESS, OUT_SIDE, SERVICE, "beside-builder"] {
            let from = "169.254.1.16".parse().unwrap();
            let said = may_connect(Some(&mut core), NOW, from, KIND, service);
            assert_eq!(said.yes.unwrap_err().0, 403, "{service}");
        }
        assert_eq!(
            bench.service_at("fe80::10".parse().unwrap()),
            Some("beside-builder")
        );
        assert_eq!(bench.service_at(DEVICE.into()), Some(SERVICE));
        assert_eq!(bench.service_at("169.254.1.3".parse().unwrap()), None);
    }

    /// Shut by its owner: nothing it asks to connect to is let; told to a core that knows it
    /// at once, and to a new mesh's core from the start; opened, it is as before.
    #[test]
    fn shut_it_connects_to_nothing() {
        const NOW: Millis = 1_000_000;
        let mut core = core(NOW);
        let mut bench = bench();
        let from: IpAddr = DEVICE.into();
        let lets = |bench: &Workbench, core: &mut Core| {
            let dials = ["8.8.8.8:22", "169.254.1.16:8080"]
                .map(|to| bench.may_dial(Some(core), NOW, from, to).yes);
            let store = may_connect(Some(core), NOW, from, KIND, STORE).yes;
            let [internet, beside] = dials;
            [internet, beside, store]
        };
        assert_eq!(
            lets(&bench, &mut core),
            [Ok(10_000), Ok(10_000), Ok(10_000)]
        );
        bench.set_shut(true, Some(&mut core));
        let mut later = super::tests::core(NOW);
        later.stopped(&InstanceName::new(SERVICE).unwrap());
        bench.state(&mut later, &mut |b| b.fill(9));
        for core in [&mut core, &mut later] {
            for no in lets(&bench, core) {
                let (status, why) = no.unwrap_err();
                assert!(status == 403 && why.contains("no grant lets it"), "{why}");
            }
        }
        bench.set_shut(false, Some(&mut core));
        assert_eq!(
            lets(&bench, &mut core),
            [Ok(10_000), Ok(10_000), Ok(10_000)]
        );
    }
}
