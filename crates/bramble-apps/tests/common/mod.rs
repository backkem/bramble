//! A small in-test world: boxes with a reconciler each, a shared map that every write reaches
//! after a delay of the test's choosing, and a host whose starts become ready (or fail) one
//! delivery later. Deliveries go in any order the test picks, one box's inbox at a time.

#![allow(dead_code, unreachable_pub)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use bramble_apps::{
    Config, Endpoint, Event, Health, Input, Output, Reconciler, Record, ReplicaEvent, ReplicaId,
    TemplateId,
};
use bramble_membership::{NodeId, SecretKey};
use bramble_state::Time;
use sha2::{Digest as _, Sha256};

/// The node id made from one byte.
pub fn id(k: u8) -> NodeId {
    SecretKey::from_bytes(&[k; 32]).node_id()
}

/// A Deployment's JSON text.
pub fn deployment(name: &str, replicas: u16, image: &str) -> String {
    format!(
        r#"{{"apiVersion":"apps/v1","kind":"Deployment","metadata":{{"name":"{name}"}},
        "spec":{{"replicas":{replicas},"selector":{{"matchLabels":{{"app":"{name}"}}}},
        "template":{{"metadata":{{"labels":{{"app":"{name}"}}}},
        "spec":{{"containers":[{{"name":"main","image":"{image}"}}]}}}}}}}}"#
    )
}

/// Placement from the document, independently of the crate: the eligible members ranked by
/// SHA-256 over "bramble-apps place" 00, the name's length byte, the name and the node id.
pub fn ranked(name: &str, eligible: &BTreeSet<NodeId>) -> Vec<NodeId> {
    let mut scored: Vec<([u8; 32], NodeId)> = eligible
        .iter()
        .map(|n| {
            let s: [u8; 32] = Sha256::new()
                .chain_update(b"bramble-apps place\0")
                .chain_update([name.len() as u8])
                .chain_update(name.as_bytes())
                .chain_update(n.as_bytes())
                .finalize()
                .into();
            (s, *n)
        })
        .collect();
    scored.sort_by(|a, b| b.cmp(a));
    scored.into_iter().map(|(_, n)| n).collect()
}

/// The same with the members in `reserve` after the others, each part in its order (decision
/// 0031).
pub fn ranked_reserve_last(
    name: &str,
    members: &BTreeSet<NodeId>,
    reserve: &BTreeSet<NodeId>,
) -> Vec<NodeId> {
    let mut all = ranked(name, members);
    all.sort_by_key(|n| reserve.contains(n));
    all
}

/// A replica the host runs.
#[derive(Clone, Debug)]
pub struct Run {
    pub app: String,
    pub template: TemplateId,
    pub ready: bool,
}

/// A stop of a ready replica: the box, the app, how many ready replicas of the app the other
/// live boxes ran at that moment (and this box besides), and what the stopping box wanted.
#[derive(Clone, Debug)]
pub struct Stopped {
    pub at: usize,
    pub app: String,
    pub left: usize,
    pub wanted: Option<u16>,
}

pub struct World {
    pub config: Config,
    pub ids: Vec<NodeId>,
    pub boxes: Vec<Option<Reconciler>>,
    pub inbox: Vec<VecDeque<Input>>,
    pub now: u64,
    pub running: BTreeMap<(usize, ReplicaId), Run>,
    /// The shared map's desired state, and the endpoints, as written.
    pub map: BTreeMap<Vec<u8>, Option<Vec<u8>>>,
    pub endpoints: BTreeMap<(usize, String), (TemplateId, u64)>,
    /// Each box's incarnation: raised at every boot.
    pub incarnations: Vec<u64>,
    /// Boxes whose starts fail.
    pub failing: BTreeSet<usize>,
    pub reserve: BTreeSet<usize>,
    pub stops: Vec<Stopped>,
    pub events: Vec<(usize, Event)>,
    pub starts: u64,
}

impl World {
    pub fn new(n: usize) -> Self {
        Self::with(n, Config::default())
    }

    pub fn with(n: usize, config: Config) -> Self {
        let ids: Vec<NodeId> = (1..=n as u8).map(id).collect();
        let mut w = Self {
            config,
            ids,
            boxes: (0..n).map(|_| None).collect(),
            inbox: vec![VecDeque::new(); n],
            now: 0,
            running: BTreeMap::new(),
            map: BTreeMap::new(),
            endpoints: BTreeMap::new(),
            incarnations: vec![1; n],
            failing: BTreeSet::new(),
            reserve: BTreeSet::new(),
            stops: Vec::new(),
            events: Vec::new(),
            starts: 0,
        };
        for i in 0..n {
            w.boot(i);
        }
        for i in 0..n {
            for j in 0..n {
                if i != j {
                    w.inbox[i].push_back(Input::Health {
                        node: w.ids[j],
                        health: Health::Up,
                    });
                }
            }
        }
        w
    }

    pub fn live(&self) -> Vec<usize> {
        (0..self.boxes.len())
            .filter(|&i| self.boxes[i].is_some())
            .collect()
    }

    fn reserve_ids(&self) -> Vec<NodeId> {
        self.reserve.iter().map(|&i| self.ids[i]).collect()
    }

    /// Boots box `i` and hands it what its map holds: the members, the reserve set, every
    /// desired record and every endpoint, its own from before among them.
    pub fn boot(&mut self, i: usize) {
        let inc = self.incarnations[i];
        let r =
            Reconciler::boot(self.config, self.ids[i], inc, Time::from_millis(self.now)).unwrap();
        self.boxes[i] = Some(r);
        self.inbox[i].clear();
        let records = self
            .map
            .iter()
            .map(|(k, v)| Record {
                key: k.clone(),
                value: v.clone(),
            })
            .collect();
        let endpoints = self
            .endpoints
            .iter()
            .map(|((n, app), (t, inc))| Endpoint {
                node: self.ids[*n],
                app: app.clone(),
                template: Some(*t),
                incarnation: *inc,
            })
            .collect();
        let q = &mut self.inbox[i];
        q.push_back(Input::Members(self.ids.clone()));
        q.push_back(Input::Reserve(
            self.reserve.iter().map(|&j| self.ids[j]).collect(),
        ));
        q.push_back(Input::Desired(records));
        for j in 0..self.ids.len() {
            if j != i {
                q.push_back(Input::Incarnation {
                    node: self.ids[j],
                    incarnation: self.incarnations[j],
                });
            }
        }
        q.push_back(Input::Endpoints(endpoints));
    }

    /// Box `i` is lost: its replicas are gone, and every other box sees it down.
    pub fn lose(&mut self, i: usize) {
        self.boxes[i] = None;
        self.inbox[i].clear();
        self.running.retain(|(b, _), _| *b != i);
        let node = self.ids[i];
        for j in self.live() {
            self.inbox[j].push_back(Input::Health {
                node,
                health: Health::Down,
            });
        }
    }

    /// Box `i` comes back with nothing running; the others see it up, and it them.
    pub fn restore(&mut self, i: usize) {
        self.incarnations[i] += 1;
        self.boot(i);
        let inc = self.incarnations[i];
        let node = self.ids[i];
        for j in self.live() {
            if j != i {
                // Gossip learns both from the box's first heartbeat of its new boot.
                self.inbox[j].push_back(Input::Incarnation {
                    node,
                    incarnation: inc,
                });
                self.inbox[j].push_back(Input::Health {
                    node,
                    health: Health::Up,
                });
                let other = self.ids[j];
                self.inbox[i].push_back(Input::Health {
                    node: other,
                    health: Health::Up,
                });
            }
        }
    }

    pub fn set_reserve(&mut self, reserve: BTreeSet<usize>) {
        self.reserve = reserve;
        let ids = self.reserve_ids();
        for j in self.live() {
            self.inbox[j].push_back(Input::Reserve(ids.clone()));
        }
    }

    pub fn give(&mut self, i: usize, input: Input) {
        self.inbox[i].push_back(input);
    }

    /// Delivers the first input of box `i`'s inbox. Returns whether there was one.
    pub fn deliver(&mut self, i: usize) -> bool {
        let Some(input) = self.inbox[i].pop_front() else {
            return false;
        };
        let now = Time::from_millis(self.now);
        let Some(r) = self.boxes[i].as_mut() else {
            return true;
        };
        let outputs = r.handle(now, input);
        self.carry(i, outputs);
        true
    }

    fn broadcast(&mut self, input: Input) {
        for j in self.live() {
            self.inbox[j].push_back(input.clone());
        }
    }

    fn carry(&mut self, i: usize, outputs: Vec<Output>) {
        for output in outputs {
            match output {
                Output::Start {
                    replica,
                    app,
                    template,
                } => {
                    self.starts += 1;
                    let event = if self.failing.contains(&i) {
                        ReplicaEvent::Failed
                    } else {
                        self.running.insert(
                            (i, replica),
                            Run {
                                app,
                                template: template.id(),
                                ready: false,
                            },
                        );
                        ReplicaEvent::Ready {
                            address: format!("{i}/{}", replica.as_u64()).into_bytes(),
                        }
                    };
                    self.inbox[i].push_back(Input::Replica { replica, event });
                }
                Output::Stop { replica } => {
                    if let Some(run) = self.running.remove(&(i, replica))
                        && run.ready
                    {
                        let left = self
                            .running
                            .values()
                            .filter(|r| r.app == run.app && r.ready)
                            .count();
                        let wanted = self.boxes[i]
                            .as_ref()
                            .and_then(|r| r.status(&run.app))
                            .map(|s| s.replicas);
                        self.stops.push(Stopped {
                            at: i,
                            app: run.app,
                            left,
                            wanted,
                        });
                    }
                }
                Output::Publish {
                    app,
                    template,
                    incarnation,
                    ..
                } => {
                    self.endpoints
                        .insert((i, app.clone()), (template, incarnation));
                    self.broadcast(Input::Endpoints(vec![Endpoint {
                        node: self.ids[i],
                        app,
                        template: Some(template),
                        incarnation,
                    }]));
                }
                Output::Withdraw { app } => {
                    self.endpoints.remove(&(i, app.clone()));
                    self.broadcast(Input::Endpoints(vec![Endpoint {
                        node: self.ids[i],
                        app,
                        template: None,
                        incarnation: 0,
                    }]));
                }
                Output::Write { request, change } => {
                    let key = change.key().to_vec();
                    let value = change.value().map(<[u8]>::to_vec);
                    self.map.insert(key.clone(), value.clone());
                    self.broadcast(Input::Desired(vec![Record { key, value }]));
                    self.inbox[i].push_back(Input::Written {
                        request,
                        written: true,
                    });
                }
                Output::Event(e) => self.events.push((i, e)),
                _ => {}
            }
        }
    }

    /// Delivers everything, picking the next box by `pick` (given the boxes with mail), until
    /// no inbox holds anything. The host's replicas count as ready from the moment their
    /// `Ready` is handed over.
    pub fn drain(&mut self, mut pick: impl FnMut(&[usize]) -> usize) {
        for _ in 0..100_000 {
            let busy: Vec<usize> = (0..self.inbox.len())
                .filter(|&i| !self.inbox[i].is_empty())
                .collect();
            if busy.is_empty() {
                return;
            }
            let i = busy[pick(&busy) % busy.len()];
            if let Some(Input::Replica {
                replica,
                event: ReplicaEvent::Ready { .. },
            }) = self.inbox[i].front()
                && let Some(run) = self.running.get_mut(&(i, *replica))
            {
                run.ready = true;
            }
            self.deliver(i);
        }
        panic!("the world does not settle");
    }

    /// Lets time pass to `until`, ticking every live box at each of their deadlines on the way,
    /// and draining after each.
    pub fn pass(&mut self, until: u64, mut pick: impl FnMut(&[usize]) -> usize) {
        self.drain(&mut pick);
        for _ in 0..10_000 {
            let next = self
                .live()
                .into_iter()
                .filter_map(|i| self.boxes[i].as_ref()?.next_deadline())
                .map(Time::as_millis)
                .filter(|t| *t <= until)
                .min();
            let Some(t) = next else {
                break;
            };
            self.now = self.now.max(t);
            for j in self.live() {
                self.inbox[j].push_back(Input::Tick);
            }
            self.drain(&mut pick);
        }
        self.now = self.now.max(until);
        for j in self.live() {
            self.inbox[j].push_back(Input::Tick);
        }
        self.drain(&mut pick);
    }

    /// The boxes running a ready replica of `app`.
    pub fn ready_on(&self, app: &str) -> BTreeSet<usize> {
        self.running
            .iter()
            .filter(|(_, r)| r.app == app && r.ready)
            .map(|((b, _), _)| *b)
            .collect()
    }

    pub fn replicas_of(&self, app: &str) -> usize {
        self.running.values().filter(|r| r.app == app).count()
    }

    /// Every live box's view of where `app` is placed, if it wants the app.
    pub fn placed(&self, app: &str) -> Vec<Option<Vec<NodeId>>> {
        self.live()
            .into_iter()
            .map(|i| self.boxes[i].as_ref()?.status(app).map(|s| s.placed))
            .collect()
    }
}
