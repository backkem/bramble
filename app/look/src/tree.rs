//! What is on the screen by its names ([`parts`]): for who does not see it, and for a hand that presses what it is
//! told by name.

use std::collections::BTreeMap;

use masonry::accesskit::{Action, Node, NodeId, Role, Toggled};
use masonry::kurbo::{Affine, Rect};
use oxidroid_xilem::{App, Ui};

/// A thing on the screen that has a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// What it is by to the interface ([`Ui::access`]).
    pub node: NodeId,
    /// What it is called: by its label, or by the words in it.
    pub name: String,
    /// It can be pressed.
    pub pressed: bool,
    /// It takes text, and this is in it.
    pub text: Option<String>,
    /// Whether it is on, for what is on or off.
    pub on: Option<bool>,
    /// How many things with a name it is in.
    pub depth: usize,
    /// Where it is, in the window's pixels.
    pub at: Rect,
    /// All of it can be seen: nothing it is in is scrolled away from it.
    pub seen: bool,
}

/// All of `ui` that has a name, in the order of the view. While a dialog is over a screen, the dialog alone.
pub fn parts<A: App>(ui: &mut Ui<A>) -> Vec<Part> {
    let (width, height) = ui.window();
    let nodes: BTreeMap<u64, Node> = (ui.spoken().into_iter())
        .map(|(id, node)| (id.0, node))
        .collect();
    let within: Vec<u64> = (nodes.values())
        .flat_map(|node| node.children().iter().map(|child| child.0))
        .collect();
    let window = Rect::new(0.0, 0.0, width.into(), height.into());
    let mut walk = Walk {
        nodes: &nodes,
        parts: Vec::new(),
        dialog: None,
    };
    for root in nodes.keys().filter(|id| !within.contains(id)) {
        walk.go(*root, Affine::IDENTITY, window, 0, false);
    }
    match walk.dialog {
        Some((from, to)) => walk.parts.drain(from..to).collect(),
        None => walk.parts,
    }
}

struct Walk<'a> {
    nodes: &'a BTreeMap<u64, Node>,
    parts: Vec<Part>,
    /// Which of them are the dialog's.
    dialog: Option<(usize, usize)>,
}

impl Walk<'_> {
    /// `clip` is what is seen of what it is in; `said`, whether that has said the words in it.
    fn go(&mut self, id: u64, from: Affine, clip: Rect, depth: usize, said: bool) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        let turn = node
            .transform()
            .map_or(Affine::IDENTITY, |by| Affine::new(by.as_coeffs()));
        let turn = from * turn;
        let at = node.bounds().unwrap_or_default();
        let at = turn.transform_rect_bbox(Rect::new(at.x0, at.y0, at.x1, at.y1));
        let pressed = node.supports_action(Action::Click);
        let writes = matches!(node.role(), Role::TextInput | Role::MultilineTextInput);
        let own = node.label().or(node.value()).map(str::to_owned);
        let name = match own {
            Some(name) if !said || pressed => name,
            None if pressed => self.words(node).join(" "),
            _ => String::new(),
        };
        let first = self.parts.len();
        let named = !name.is_empty() || writes;
        if named {
            let shown = clip.intersect(at);
            self.parts.push(Part {
                node: NodeId(id),
                name,
                pressed,
                text: writes.then(|| node.value().unwrap_or_default().to_owned()),
                on: node.toggled().map(|on| on == Toggled::True),
                depth,
                at,
                // Each length is rounded to a whole one, which may leave a pixel over.
                seen: shown.width() + 1.0 >= at.width() && shown.height() + 1.0 >= at.height(),
            });
        }
        let clip = match node.clips_children() {
            true => clip.intersect(at),
            false => clip,
        };
        for child in node.children() {
            let depth = depth + usize::from(named);
            self.go(child.0, turn, clip, depth, said || pressed);
        }
        if node.is_modal() {
            self.dialog = Some((first, self.parts.len()));
        }
    }

    /// The words in a thing, but for those in another that is pressed for itself.
    fn words(&self, node: &Node) -> Vec<String> {
        let mut words = Vec::new();
        for child in node.children() {
            let Some(child) = self.nodes.get(&child.0) else {
                continue;
            };
            if child.supports_action(Action::Click) {
                continue;
            }
            match child.label().or(child.value()) {
                Some(word) => words.push(word.to_owned()),
                None => words.extend(self.words(child)),
            }
        }
        words
    }
}
