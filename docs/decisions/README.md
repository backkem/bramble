# Decisions

Short records of decisions a reader would otherwise have to rediscover: the context, the
decision, and what was not chosen. They are numbered in the order they were taken and are not
rewritten afterwards; a later record that changes an earlier one says so. Many also record
measures and findings, with the machine they were taken on.

The records were written in the development tree, which holds more than the public tree does
(decision 0036). Where a record names one of these, it is there and not published yet:

- the seeded simulator, `crates/bramble-sim`, and its scenarios and invariants (decision 0007);
- the scenario tests on wasmnet, `scenarios/`, with their harness, journals, captures and measures;
- the karyon spike, `components/karyon-probe` (decision 0005);
- the terminal spike's code, `spikes/terminal` (decision 0039), removed when the terminal was
  built (`components/bramble-terminal`); it is in this tree's history;
- the page's mock-up, `docs/target/`, which the page in `web/` has replaced (decision 0022);
- the working plan, `PLAN.md`, with its rungs (O1, O2, ...), milestones (M0 to M6) and design
  defaults (D1 to D14). In the public tree, `docs/roadmap.md` says where things stand in plain
  words.
