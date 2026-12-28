//! The fifth consumer: the apps (decisions 0016 and 0017). The `bramble-apps` reconciler on the
//! node, fed as its crate asks, its writes carried to the shared map, and its replicas started
//! and stopped by the box's app host (`apphost.rs`).
//!
//! It sends nothing on links (channel 5 carries nothing) and keeps nothing in the state store.
//! It hears:
//!
//! - from gossip, the members, their health and their incarnations, this box's own among them;
//! - from the map, every entry that changed (all of them at boot): desired state (`apps/…`),
//!   the boxes' node facts (a box that states a label, low power or ephemeral, is in reserve,
//!   decision 0031; the site a box states spreads placement, decision 0026) and the boxes'
//!   endpoints of the reconciler (`ep/<app>/managed`, `bramble-appnet`);
//! - the answers to the writes it asked of the map;
//! - from the host, what became of each replica it asked the app host for.
//!
//! The machine boots once gossip has told this box's own incarnation (the box is a member):
//! until then nothing can be run, and what was heard meanwhile is handed over at once. Its
//! deadline is the consumer's.
//!
//! **Writes.** An endpoint it publishes is written under this box's owned key
//! `ep/<app>/managed`: version 2 of the record, with the template, the incarnation and the
//! address the app host gave. A withdrawal deletes the key. Desired state is written as asked,
//! and the owner's request is answered once the map's write is durable.
//!
//! Commands: `app-apply <deployment>` (the Deployment's JSON in the node's text form, `text.rs`:
//! one word, every byte kept, so a document of many lines arrives on one with its line ends as
//! `%0A` and its spaces as `%20`), `app-delete <name>` and `app-status <name>`. Events: `app-ready`,
//! `app-failed`, `app-cannot-run`, `app-stand-in`, `app-step-back`, `app-refused`,
//! `app-publish`, `app-withdraw`.

use std::collections::{BTreeMap, BTreeSet};

use bramble_appnet::{Endpoint, MANAGED, Name};
use bramble_apps::{
    Config, DESIRED_PREFIX, Deployment, Endpoint as AppEndpoint, Error, Event, Health, Input,
    MAX_DESIRED, Output, Reconciler, Record, Reply, TemplateId,
};
use bramble_facts::Facts;
use bramble_gossip::Time;
use bramble_keys::NodeId;
use bramble_state::{Change, Entry};

use crate::apphost;
use crate::clients::Desire;
use crate::consumer::{Consumer, Note, Request};
use crate::lines::event_line;
use crate::link::Channel;
use crate::s3::Answer;
use crate::text::parse_value;

/// The apps' prefix in the state store (they keep nothing there).
pub(crate) const PREFIX: &[u8] = b"apps/";

/// What an asked write of the map was for.
enum Asked {
    /// The reconciler's desired-state write, by its request.
    Desired(u64),
    /// This box's endpoint of an app.
    Endpoint(String),
}

/// An owner's request, as the line that answers it needs it.
struct Command {
    word: &'static str,
    app: String,
    /// The store interface's token, for a request that came over HTTP (decision 0052).
    token: Option<u64>,
}

/// The apps as a consumer.
pub(crate) struct Apps {
    id: NodeId,
    config: Config,
    machine: Option<Reconciler>,
    members: Vec<NodeId>,
    health: BTreeMap<NodeId, bramble_gossip::Health>,
    incarnations: BTreeMap<NodeId, u64>,
    /// Boxes whose facts state a label: in reserve (decision 0031).
    labelled: BTreeSet<NodeId>,
    /// The reserve set as last handed over.
    reserve: Vec<NodeId>,
    /// Boxes whose facts state that they run images by reference (decision 0070).
    runs: BTreeSet<NodeId>,
    /// The members among them, as last handed over.
    runs_given: Vec<NodeId>,
    /// The site each box states in its facts, for those that state one.
    sites: BTreeMap<NodeId, Vec<u8>>,
    /// The sites as last handed over.
    sites_given: BTreeMap<NodeId, Vec<u8>>,
    /// Desired state as the map holds it.
    desired: BTreeMap<Vec<u8>, Vec<u8>>,
    /// The apps there that an app or the workbench made, each with its maker (decision 0077).
    made: BTreeMap<String, String>,
    /// The boxes' endpoints of the reconciler, decoded.
    endpoints: BTreeMap<(NodeId, String), AppEndpoint>,
    next: u64,
    asked: BTreeMap<u64, Asked>,
    commands: BTreeMap<u64, Command>,
    /// The name this box's front holds for each app on its site's LAN (decision 0030).
    lan_held: BTreeMap<String, String>,
    /// The box's app grant, if it was given one (decision 0077, a shortcut).
    grant: Option<bramble_access::AppGrant>,
    /// The port of this machine's loopback the apps are opened at, if one is.
    page_port: Option<u16>,
    /// Why the last replica of an app failed on this box, since the app was last changed, and
    /// whether the box gave up on it.
    troubles: BTreeMap<String, (String, bool)>,
}

impl Apps {
    /// The boxes the app `name` is placed on, as the reconciler sees it now: those meant to run a
    /// replica, which start one if they run none. Empty for an app placed nowhere.
    pub(crate) fn placed(&self, name: &str) -> Vec<NodeId> {
        let status = self.machine.as_ref().and_then(|m| m.status(name));
        status.map_or_else(Vec::new, |s| s.placed)
    }

    /// The consumer of node `id`.
    pub(crate) fn new(id: NodeId) -> Apps {
        Apps {
            id,
            config: Config::default(),
            machine: None,
            members: Vec::new(),
            health: BTreeMap::new(),
            incarnations: BTreeMap::new(),
            labelled: BTreeSet::new(),
            reserve: Vec::new(),
            runs: BTreeSet::new(),
            runs_given: Vec::new(),
            sites: BTreeMap::new(),
            sites_given: BTreeMap::new(),
            desired: BTreeMap::new(),
            made: BTreeMap::new(),
            endpoints: BTreeMap::new(),
            next: 1,
            asked: BTreeMap::new(),
            commands: BTreeMap::new(),
            lan_held: BTreeMap::new(),
            grant: None,
            page_port: None,
            troubles: BTreeMap::new(),
        }
    }

    /// The box's app grant (decision 0077, a shortcut): the app it names may apply apps of its
    /// own, held to the grant's bounds (`crate::made`).
    pub(crate) fn with_grant(mut self, grant: Option<bramble_access::AppGrant>) -> Apps {
        self.grant = grant;
        self
    }

    /// The port of this machine's loopback the apps are opened at (`page-port`), told with their list.
    pub(crate) fn with_page_port(mut self, port: Option<u16>) -> Apps {
        self.page_port = port;
        self
    }

    /// The apps that an app or the workbench made, each with its maker.
    pub(crate) fn made(&self) -> &BTreeMap<String, String> {
        &self.made
    }

    /// The app host said why a replica of `app` failed.
    pub(crate) fn failed(&mut self, app: String, why: String) {
        self.troubles.entry(app).or_default().0 = why;
    }

    /// What is said of an app besides its replicas: its image, and why it does not run here.
    fn more(&self, app: &str) -> Vec<(&'static str, String)> {
        let text = self.desired.get(&bramble_apps::desired_key(app));
        let image = (text.and_then(|t| Deployment::parse(t).ok()))
            .map(|d| ("image", d.template().image().to_owned()));
        let mut fields: Vec<_> = image.into_iter().collect();
        if let Some((why, gave_up)) = self.troubles.get(app) {
            fields.push(("why", why.clone()));
            if *gave_up {
                fields.push(("cannot-run", "yes".to_owned()));
            }
        }
        fields
    }

    /// The list `by` asked for: what its grant gives it, and each of its apps; every app for the
    /// owner.
    fn list(&self, by: Option<&str>) -> String {
        let apps: Vec<(String, Option<String>)> = crate::made::desired_apps(&self.desired)
            .into_iter()
            .filter(|(_, maker)| by.is_none() || maker.as_deref() == by)
            .collect();
        let mut head = vec![("boxes", self.members.len().max(1).to_string())];
        if let (Some(_), Some(g)) = (by, &self.grant) {
            head.push(("prefix", g.prefix().to_owned()));
            head.push(("made", format!("{}/{}", apps.len(), g.count())));
        }
        head.extend(self.page_port.map(|p| ("page-port", p.to_string())));
        let mut text = event_line("apps", &head);
        for (name, _) in apps {
            let status = self.machine.as_ref().and_then(|m| m.status(&name));
            let ready = status.map_or(0, |s| s.ready.len());
            let mut fields = vec![("name", name.clone()), ("ready", ready.to_string())];
            fields.extend(self.more(&name));
            text.push_str(&event_line("app", &fields));
        }
        text
    }

    /// The name visitors use for `app` on this box's LAN (decision 0030): the one this box's
    /// front holds for it, or else the LAN name its desired state gives, with `.local`; none for
    /// an app with no HTTP endpoint or no valid desired state.
    fn lan_name(&self, app: &str) -> Option<String> {
        if let Some(held) = self.lan_held.get(app) {
            return Some(held.clone());
        }
        let mut key = DESIRED_PREFIX.to_vec();
        key.extend_from_slice(app.as_bytes());
        let d = Deployment::parse(self.desired.get(&key)?).ok()?;
        let http = d
            .template()
            .ports()
            .first()
            .is_some_and(|p| p.protocol == bramble_apps::Protocol::Tcp);
        http.then(|| format!("{}.local", d.lan_name()))
    }

    fn id(&mut self) -> u64 {
        let id = self.next;
        self.next += 1;
        id
    }

    /// Hands `inputs` to the machine, if it runs, and carries out what it says.
    fn feed(&mut self, now: Time, inputs: Vec<Input>) -> Vec<Request> {
        let mut out = Vec::new();
        for input in inputs {
            let Some(machine) = self.machine.as_mut() else {
                return out;
            };
            let outputs = machine.handle(at(now), input);
            out.extend(self.carry(outputs));
        }
        out
    }

    /// Boots the machine in this box's `incarnation`, and hands it what was heard so far.
    fn boot(&mut self, now: Time, incarnation: u64) -> Vec<Request> {
        let Ok(machine) = Reconciler::boot(self.config, self.id, incarnation, at(now)) else {
            return Vec::new();
        };
        self.machine = Some(machine);
        let mut inputs = vec![Input::Members(self.members.clone())];
        inputs.push(Input::Reserve(self.reserve.clone()));
        inputs.push(Input::RunsImages(self.runs_given.clone()));
        self.sites_given.clone_from(&self.sites);
        inputs.push(Input::Sites(sites_list(&self.sites)));
        for (node, h) in &self.health {
            inputs.push(Input::Health {
                node: *node,
                health: health(*h),
            });
        }
        for (node, incarnation) in &self.incarnations {
            inputs.push(Input::Incarnation {
                node: *node,
                incarnation: *incarnation,
            });
        }
        let records: Vec<Record> = self
            .desired
            .iter()
            .map(|(k, v)| Record {
                key: k.clone(),
                value: Some(v.clone()),
            })
            .collect();
        if !records.is_empty() {
            inputs.push(Input::Desired(records));
        }
        let endpoints: Vec<AppEndpoint> = self.endpoints.values().cloned().collect();
        if !endpoints.is_empty() {
            inputs.push(Input::Endpoints(endpoints));
        }
        self.feed(now, inputs)
    }

    /// The reserve set, if it changed: the members whose facts state a label.
    fn reserve_input(&mut self) -> Option<Input> {
        let reserve: Vec<NodeId> = self
            .members
            .iter()
            .filter(|m| self.labelled.contains(m))
            .copied()
            .collect();
        (reserve != self.reserve).then(|| {
            self.reserve.clone_from(&reserve);
            Input::Reserve(reserve)
        })
    }

    /// The members that run images by reference, if they changed: those whose facts state it.
    fn runs_input(&mut self) -> Option<Input> {
        let runs: Vec<NodeId> = self
            .members
            .iter()
            .filter(|m| self.runs.contains(m))
            .copied()
            .collect();
        (runs != self.runs_given).then(|| {
            self.runs_given.clone_from(&runs);
            Input::RunsImages(runs)
        })
    }

    /// The sites, if they changed since last handed over.
    fn sites_input(&mut self) -> Option<Input> {
        (self.sites != self.sites_given).then(|| {
            self.sites_given.clone_from(&self.sites);
            Input::Sites(sites_list(&self.sites))
        })
    }

    fn entries(&mut self, now: Time, entries: &[Entry]) -> Vec<Request> {
        let mut records = Vec::new();
        let mut endpoints = Vec::new();
        for entry in entries {
            let key = entry.key();
            if key.starts_with(DESIRED_PREFIX) {
                let app = key.get(DESIRED_PREFIX.len()..).unwrap_or_default();
                let app = String::from_utf8_lossy(app).into_owned();
                self.troubles.remove(&app);
                match (entry.value()).and_then(crate::made::mark) {
                    Some(maker) => self.made.insert(app, maker),
                    None => self.made.remove(&app),
                };
                match entry.value() {
                    Some(v) => self.desired.insert(key.to_vec(), v.to_vec()),
                    None => self.desired.remove(key),
                };
                records.push(Record {
                    key: key.to_vec(),
                    value: entry.value().map(<[u8]>::to_vec),
                });
            } else if let Some(owner) = bramble_facts::owner_of(key) {
                let facts = entry.value().and_then(|v| Facts::decode(v).ok());
                if facts.as_ref().is_some_and(Facts::reserve) {
                    self.labelled.insert(owner);
                } else {
                    self.labelled.remove(&owner);
                }
                if facts.as_ref().is_some_and(Facts::runs_images) {
                    self.runs.insert(owner);
                } else {
                    self.runs.remove(&owner);
                }
                match facts.as_ref().and_then(Facts::site) {
                    Some(site) => self.sites.insert(owner, site.as_bytes().to_vec()),
                    None => self.sites.remove(&owner),
                };
            } else if let Some((owner, app, replica)) = bramble_appnet::endpoint_of(key)
                && replica.as_str() == MANAGED
            {
                let record = entry.value().and_then(|v| Endpoint::decode(v).ok());
                let e = AppEndpoint {
                    node: owner,
                    app: app.to_string(),
                    template: record
                        .and_then(|r| r.template())
                        .map(TemplateId::from_bytes),
                    incarnation: record.map_or(0, |r| r.incarnation()),
                };
                self.endpoints.insert((owner, app.to_string()), e.clone());
                endpoints.push(e);
            }
        }
        let mut inputs: Vec<Input> = self.reserve_input().into_iter().collect();
        inputs.extend(self.runs_input());
        inputs.extend(self.sites_input());
        if !records.is_empty() {
            inputs.push(Input::Desired(records));
        }
        if !endpoints.is_empty() {
            inputs.push(Input::Endpoints(endpoints));
        }
        self.feed(now, inputs)
    }

    /// The machine's outputs as requests, in its order: map writes (told to the map), stops
    /// and starts (for the app host), lines.
    fn carry(&mut self, outputs: Vec<Output>) -> Vec<Request> {
        let mut out = Vec::new();
        for output in outputs {
            match output {
                Output::Publish {
                    app,
                    template,
                    incarnation,
                    address,
                } => {
                    let Some((record, key)) = self.record(&app, template, incarnation, &address)
                    else {
                        out.push(error(format!("{app}: an address the app host never gives")));
                        continue;
                    };
                    out.push(line(
                        "app-publish",
                        &[
                            ("app", app.clone()),
                            ("template", template.to_string()),
                            ("incarnation", incarnation.to_string()),
                            (
                                "address",
                                std::net::SocketAddr::new(record.address().into(), record.port())
                                    .to_string(),
                            ),
                        ],
                    ));
                    out.extend(self.ask(Change::put(key, record.encode()), Asked::Endpoint(app)));
                }
                Output::Withdraw { app } => {
                    let Some(name) = Name::new(&app) else {
                        continue;
                    };
                    out.push(line("app-withdraw", &[("app", app.clone())]));
                    let key = bramble_appnet::endpoint_key(&self.id, &name, &managed());
                    out.extend(self.ask(Change::delete(key), Asked::Endpoint(app)));
                }
                Output::Write { request, change } => {
                    out.extend(self.ask(change, Asked::Desired(request)));
                }
                Output::Stop { replica } => out.push(Request::StopReplica {
                    replica: replica.as_u64(),
                }),
                Output::Start {
                    replica,
                    app,
                    template,
                } => {
                    let incarnation = self.incarnations.get(&self.id).copied().unwrap_or(0);
                    out.push(Request::StartReplica {
                        replica: replica.as_u64(),
                        app,
                        template: Box::new(template),
                        incarnation,
                    });
                }
                Output::Reply { request, reply } => {
                    let command = self.commands.remove(&request);
                    let lan = command.as_ref().and_then(|c| self.lan_name(&c.app));
                    let token = command.as_ref().and_then(|c| c.token);
                    let status = match &reply {
                        Reply::NotFound => 404,
                        Reply::Refused(Error::Invalid(_) | Error::Name) => 400,
                        Reply::Refused(_) => 503,
                        _ => 200,
                    };
                    let made_by = command
                        .as_ref()
                        .and_then(|c| crate::made::maker(&self.desired, &c.app))
                        .flatten();
                    let more = (command.as_ref()).map_or_else(Vec::new, |c| self.more(&c.app));
                    let line = reply_line(command, reply, lan, made_by, more);
                    if let (Some(token), Request::Print(text)) = (token, &line) {
                        out.push(Request::Answer {
                            token,
                            answer: Answer::Desired {
                                status,
                                line: text.clone(),
                                refused: None,
                            },
                        });
                    }
                    out.push(line);
                }
                Output::Event(event) => {
                    match &event {
                        Event::Ready { app, .. } => drop(self.troubles.remove(app)),
                        Event::CannotRun { app, .. } => {
                            self.troubles.entry(app.clone()).or_default().1 = true;
                        }
                        Event::Unplaced { app, .. } => {
                            let why = "no box here runs an app brought as a file".to_owned();
                            self.troubles.insert(app.clone(), (why, true));
                        }
                        _ => {}
                    }
                    out.push(event_of(event));
                }
                _ => {}
            }
        }
        out
    }

    /// The endpoint record and key for a publish, from the app host's address bytes.
    fn record(
        &self,
        app: &str,
        template: TemplateId,
        incarnation: u64,
        address: &[u8],
    ) -> Option<(Endpoint, Vec<u8>)> {
        let (kind, ip, port) = apphost::parse_address(address)?;
        let record =
            Endpoint::new(kind, ip, port, incarnation)?.with_template(*template.as_bytes());
        let key = bramble_appnet::endpoint_key(&self.id, &Name::new(app)?, &managed());
        Some((record, key))
    }

    fn ask(&mut self, change: Change, why: Asked) -> Vec<Request> {
        let request = self.id();
        self.asked.insert(request, why);
        vec![Request::Tell(Note::Write {
            asker: Channel::APPS,
            request,
            change,
        })]
    }

    fn written(&mut self, now: Time, request: u64, written: bool) -> Vec<Request> {
        match self.asked.remove(&request) {
            Some(Asked::Desired(request)) => {
                self.feed(now, vec![Input::Written { request, written }])
            }
            Some(Asked::Endpoint(app)) if !written => vec![error(format!(
                "the map refused this box's endpoint of {app}"
            ))],
            _ => Vec::new(),
        }
    }

    /// A request for desired state from the store interface (decision 0052), already found to
    /// be the owner's, or (`by`) the app's that the box's grant names: handled as the console's
    /// `app-apply`, `app-delete` or `app-status`, and answered to `token` as well as printed. An
    /// app's request is first held to the grant's bounds (decision 0077), and its apply written
    /// with the mark and the grant's image.
    pub(crate) fn desire(
        &mut self,
        now: Time,
        token: u64,
        desire: Desire,
        by: Option<String>,
    ) -> Vec<Request> {
        let request = self.id();
        let answer = |status: u16, word: &str, why: String, refused: Option<String>| {
            let line = event_line("reply", &[("command", word.to_owned()), ("refused", why)]);
            vec![
                Request::Answer {
                    token,
                    answer: Answer::Desired {
                        status,
                        line: line.clone(),
                        refused,
                    },
                },
                Request::Print(line),
            ]
        };
        // A bound of the grant: `403`, its words in `bramble-refused`, and the grant's line.
        let bound = |app: &str, op: &str, name: &str, why: String| {
            let mut out = vec![line(
                "app-grant",
                &[
                    ("refused", "yes".to_owned()),
                    ("app", app.to_owned()),
                    ("op", op.to_owned()),
                    ("name", name.to_owned()),
                    ("reason", why.clone()),
                ],
            )];
            out.extend(answer(403, &format!("app-{op}"), why.clone(), Some(why)));
            out
        };
        // A made app's delete or status: only of one its maker made.
        if let (Some(maker), Desire::Delete(name) | Desire::Status(name) | Desire::Image(name)) =
            (&by, &desire)
        {
            let refusal = match &self.grant {
                Some(g) => crate::made::change(g, &self.desired, name).err(),
                None => Some("no app grant".to_owned()),
            };
            if let Some(why) = refusal {
                let op = match desire {
                    Desire::Status(_) => "status",
                    Desire::Image(_) => "image",
                    _ => "delete",
                };
                return bound(maker, op, name, why);
            }
        }
        let mut applied = None;
        let (input, word, app) = match desire {
            Desire::List => {
                let answer = Answer::Desired {
                    status: 200,
                    line: self.list(by.as_deref()),
                    refused: None,
                };
                return vec![Request::Answer { token, answer }];
            }
            Desire::Image(name) => {
                let text = self.desired.get(&bramble_apps::desired_key(&name));
                let app = text.and_then(|t| Deployment::parse(t).ok());
                let answer = match app.as_ref().map(|d| d.template().image_ref()) {
                    Some(Some(image)) => Answer::Image(image.key()),
                    // One of the boxes' own components: nobody brought a file.
                    Some(None) => return answer(404, "app-image", "no file".to_owned(), None),
                    None => return answer(404, "app-image", "no such app".to_owned(), None),
                };
                return vec![Request::Answer { token, answer }];
            }
            Desire::Apply { name, mut text } => {
                let named = Deployment::parse(&text).map(|d| d.name().to_owned());
                if let Ok(named) = &named
                    && *named != name
                {
                    let why = format!("the path names {name}, the Deployment {named}");
                    return answer(400, "app-apply", why, None);
                }
                if let Some(maker) = &by {
                    let Some(grant) = &self.grant else {
                        return bound(maker, "apply", &name, "no app grant".to_owned());
                    };
                    match crate::made::apply(grant, &self.desired, &name, &text) {
                        Ok((written, made)) => {
                            text = written;
                            applied = Some(line(
                                "app-grant",
                                &[
                                    ("applied", "yes".to_owned()),
                                    ("app", maker.clone()),
                                    ("name", name.clone()),
                                    ("made", format!("{made}/{}", grant.count())),
                                ],
                            ));
                        }
                        Err(crate::made::Refused::Invalid(why)) => {
                            return answer(400, "app-apply", why, None);
                        }
                        Err(crate::made::Refused::Bound(why)) => {
                            return bound(maker, "apply", &name, why);
                        }
                    }
                }
                (Input::Apply { request, text }, "app-apply", name)
            }
            Desire::Delete(name) => (
                Input::Delete {
                    request,
                    name: name.clone(),
                },
                "app-delete",
                name,
            ),
            Desire::Status(name) => (
                Input::Status {
                    request,
                    name: name.clone(),
                },
                "app-status",
                name,
            ),
        };
        if self.machine.is_none() {
            return answer(503, word, "not a member".to_owned(), None);
        }
        self.commands.insert(
            request,
            Command {
                word,
                app,
                token: Some(token),
            },
        );
        let mut out: Vec<Request> = applied.into_iter().collect();
        out.extend(self.feed(now, vec![input]));
        out
    }

    fn command_input(&mut self, words: &[&str]) -> Result<(Input, Command), String> {
        let args = words.get(1..).unwrap_or_default();
        let request = self.id();
        match (words.first().copied(), args) {
            (Some("app-apply"), [text]) => {
                let text = parse_value(text).map_err(|e| format!("app-apply: {e}"))?;
                if text.len() > MAX_DESIRED {
                    return Err(format!(
                        "app-apply: a document of {} bytes; at most {MAX_DESIRED}",
                        text.len()
                    ));
                }
                let app = Deployment::parse(&text)
                    .map(|d| d.name().to_owned())
                    .unwrap_or_default();
                Ok((
                    Input::Apply { request, text },
                    Command {
                        word: "app-apply",
                        token: None,
                        app,
                    },
                ))
            }
            (Some("app-delete"), [name]) => Ok((
                Input::Delete {
                    request,
                    name: (*name).to_owned(),
                },
                Command {
                    word: "app-delete",
                    token: None,
                    app: (*name).to_owned(),
                },
            )),
            (Some("app-status"), [name]) => Ok((
                Input::Status {
                    request,
                    name: (*name).to_owned(),
                },
                Command {
                    word: "app-status",
                    token: None,
                    app: (*name).to_owned(),
                },
            )),
            _ => Err(
                "usage: app-apply <deployment as text>, app-delete <name>, app-status <name>"
                    .to_owned(),
            ),
        }
    }
}

fn managed() -> Name {
    Name::new(MANAGED).unwrap_or_else(|| unreachable!("`managed` is a name"))
}

/// The sites as the machine takes them.
fn sites_list(sites: &BTreeMap<NodeId, Vec<u8>>) -> Vec<(NodeId, Vec<u8>)> {
    sites.iter().map(|(n, s)| (*n, s.clone())).collect()
}

fn at(now: Time) -> bramble_state::Time {
    bramble_state::Time::from_millis(now.as_millis())
}

fn health(h: bramble_gossip::Health) -> Health {
    match h {
        bramble_gossip::Health::Up => Health::Up,
        bramble_gossip::Health::Suspect => Health::Suspect,
        _ => Health::Down,
    }
}

fn line(kind: &str, fields: &[(&str, String)]) -> Request {
    Request::Print(event_line(kind, fields))
}

fn error(reason: String) -> Request {
    line("error", &[("reason", reason)])
}

fn ids(nodes: &[NodeId]) -> String {
    nodes
        .iter()
        .map(NodeId::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn reply_line(
    command: Option<Command>,
    reply: Reply,
    lan: Option<String>,
    made_by: Option<String>,
    more: Vec<(&'static str, String)>,
) -> Request {
    let (word, app) = command.map_or(("?", String::new()), |c| (c.word, c.app));
    let mut fields = vec![("command", word.to_owned()), ("app", app)];
    match reply {
        Reply::Applied => fields.push(("applied", "yes".to_owned())),
        Reply::Deleted => fields.push(("deleted", "yes".to_owned())),
        Reply::NotFound => fields.push(("found", "no".to_owned())),
        Reply::Status(s) => {
            fields.push(("replicas", s.replicas.to_string()));
            fields.push(("template", s.template.to_string()));
            fields.push(("placed", ids(&s.placed)));
            fields.push(("ready", ids(&s.ready)));
            fields.push(("older", ids(&s.older)));
            if let Some(by) = made_by {
                fields.push(("made-by", by));
            }
            if let Some(lan) = lan {
                fields.push(("lan-name", lan));
            }
            fields.extend(more);
        }
        Reply::Refused(Error::Invalid(why)) => fields.push(("refused", why.to_string())),
        Reply::Refused(e) => fields.push(("refused", e.to_string())),
        other => fields.push(("text", format!("{other:?}"))),
    }
    line("reply", &fields)
}

fn event_of(event: Event) -> Request {
    match event {
        Event::Ready { app, template } => line(
            "app-ready",
            &[("app", app), ("template", template.to_string())],
        ),
        Event::Failed {
            app,
            template,
            failures,
        } => line(
            "app-failed",
            &[
                ("app", app),
                ("template", template.to_string()),
                ("failures", failures.to_string()),
            ],
        ),
        Event::CannotRun { app, template } => line(
            "app-cannot-run",
            &[("app", app), ("template", template.to_string())],
        ),
        Event::Unplaced { app, template } => line(
            "app-cannot-run",
            &[
                ("app", app),
                ("template", template.to_string()),
                ("reason", "no-member-runs-images".to_owned()),
            ],
        ),
        Event::StandIn { app } => line("app-stand-in", &[("app", app)]),
        Event::StepBack { app } => line("app-step-back", &[("app", app)]),
        Event::Refused { app, why } => line("app-refused", &[("app", app), ("why", why)]),
        other => line("app-event", &[("text", format!("{other:?}"))]),
    }
}

impl Consumer for Apps {
    fn channel(&self) -> Channel {
        Channel::APPS
    }

    fn prefix(&self) -> &'static [u8] {
        PREFIX
    }

    fn words(&self) -> &'static [&'static str] {
        &["app-apply", "app-delete", "app-status"]
    }

    fn command(
        &mut self,
        now: Time,
        words: &[&str],
        _random: &mut dyn FnMut(&mut [u8]),
    ) -> Vec<Request> {
        let word = words.first().copied().unwrap_or_default().to_owned();
        let refuse = |why: String| {
            vec![line(
                "reply",
                &[("command", word.clone()), ("refused", why)],
            )]
        };
        let (input, command) = match self.command_input(words) {
            Ok(x) => x,
            Err(why) => return refuse(why),
        };
        if self.machine.is_none() {
            return refuse("not a member".to_owned());
        }
        let request = match &input {
            Input::Apply { request, .. }
            | Input::Delete { request, .. }
            | Input::Status { request, .. } => *request,
            _ => 0,
        };
        self.commands.insert(request, command);
        self.feed(now, vec![input])
    }

    /// Nothing travels on this consumer's channel.
    fn link_up(&mut self, _now: Time, _peer: NodeId) -> Vec<Request> {
        Vec::new()
    }

    fn link_down(&mut self, _now: Time, _peer: NodeId) -> Vec<Request> {
        Vec::new()
    }

    fn message(&mut self, _now: Time, _peer: NodeId, _bytes: Vec<u8>) -> Vec<Request> {
        Vec::new()
    }

    fn hear(&mut self, now: Time, note: &Note) -> Vec<Request> {
        match note {
            Note::LanHeld(held) => {
                self.lan_held.clone_from(held);
                Vec::new()
            }
            Note::Members(members) => {
                self.members.clone_from(members);
                self.health.retain(|m, _| members.contains(m));
                self.incarnations.retain(|m, _| members.contains(m));
                let mut inputs = vec![Input::Members(members.clone())];
                inputs.extend(self.reserve_input());
                inputs.extend(self.runs_input());
                self.feed(now, inputs)
            }
            Note::Health(node, h) => {
                self.health.insert(*node, *h);
                self.feed(
                    now,
                    vec![Input::Health {
                        node: *node,
                        health: health(*h),
                    }],
                )
            }
            Note::Incarnation(node, incarnation) => {
                self.incarnations.insert(*node, *incarnation);
                if *node == self.id && self.machine.is_none() {
                    return self.boot(now, *incarnation);
                }
                self.feed(
                    now,
                    vec![Input::Incarnation {
                        node: *node,
                        incarnation: *incarnation,
                    }],
                )
            }
            Note::Entries(entries) => self.entries(now, entries),
            Note::Written {
                asker,
                request,
                written,
            } if *asker == Channel::APPS => self.written(now, *request, *written),
            Note::Replica { replica, event } => self.feed(
                now,
                vec![Input::Replica {
                    replica: bramble_apps::ReplicaId::from_u64(*replica),
                    event: event.clone(),
                }],
            ),
            _ => Vec::new(),
        }
    }

    fn tick(&mut self, now: Time) -> Vec<Request> {
        self.feed(now, vec![Input::Tick])
    }

    fn next_deadline(&self) -> Option<Time> {
        self.machine
            .as_ref()?
            .next_deadline()
            .map(|t| Time::from_millis(t.as_millis()))
    }
}
