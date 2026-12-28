//! Each command as somebody at a workbench types it, against a box and a development environment that are made up.

#![cfg(unix)]

mod made_up;

use std::fs;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use made_up::{Answer, Asked, Server, place, ran, says};

/// The box's word before each request of a command.
const ALONE: &str = "apps boxes=1 prefix=lab- made=1/20 page-port=8023\n";

/// A command by its name, in the home `at`, as the shell runs it.
fn as_named(name: &str, at: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bramble-bench"));
    command
        .arg0(format!("/usr/local/bin/{name}"))
        .current_dir(at);
    command
        .env("HOME", at)
        .env("BOX", "http://127.0.0.1:9")
        .env("DEVENVS", at.join("devenvs"));
    command.env("no_proxy", "*");
    command
}

fn at_box(name: &str, at: &Path, node: &Server) -> Command {
    let mut command = as_named(name, at);
    command.env("BOX", format!("http://127.0.0.1:{}", node.port));
    command
}

/// Writes that an environment answers at this port. A name is where it is, so it is called `localhost`.
fn environment(at: &Path, port: u16) {
    fs::create_dir_all(at.join("devenvs")).unwrap();
    let text = format!(
        "bramble-devenv 1\nname localhost\nabout Made-up apps\nversion 0.1\nat {port} /dev\nmark app.txt\nverb check is it right\nverb test its tests\nverb build the app\nguide app how it is written\nguide view how what draws is written\n"
    );
    fs::write(at.join("devenvs/localhost"), text).unwrap();
}

fn project(at: &Path) -> PathBuf {
    let project = at.join("shop");
    fs::create_dir_all(project.join("src")).unwrap();
    fs::write(project.join("app.txt"), "name: \"the-shop\"\n").unwrap();
    fs::write(project.join("src/a.txt"), "words\n").unwrap();
    fs::write(project.join(".hidden"), "mine\n").unwrap();
    project
}

fn lines(node: &Server) -> Vec<String> {
    node.asked().into_iter().map(|a| a.line).collect()
}

fn hash_of(file: &Path) -> String {
    let (_, said, _) = ran(Command::new("sha256sum").arg(file));
    said[..64].to_owned()
}

/// A box that takes everything; the app runs at the third look.
fn willing(asked: &Asked, before: usize) -> Answer {
    match &*asked.line {
        "GET /_apps" => says(200, ALONE),
        line if line.starts_with("PUT /") => says(200, ""),
        "GET /_apps/lab-it" if before == 0 => says(404, "app refused=no-such-app"),
        "GET /_apps/lab-it" if before == 1 => says(200, "app name=lab-it ready= placed=a\n"),
        _ => says(200, "app name=lab-it ready=a placed=a\n"),
    }
}

#[test]
fn a_file_goes_onto_the_box_and_its_address_alone_is_the_answer() {
    let at = place("file");
    fs::write(at.join("it.wasm"), "an app bramble-source").unwrap();
    let node = Server::new(willing);
    let (code, out, err) = ran(at_box("deploy", &at, &node).arg("it.wasm"));
    assert_eq!(
        (code, &*out),
        (0, "http://lab-it.localhost:8023/\n"),
        "{err}"
    );
    assert_eq!(
        err,
        "deploy: as a file, with its source in it, for another device: http://workbench.localhost:8023/apps/lab-it.wasm\n"
    );
    let hash = hash_of(&at.join("it.wasm"));
    let asked = node.asked();
    let of: Vec<_> = asked.iter().map(|a| &*a.line).collect();
    let image = format!("PUT /_images/{hash}");
    let look = "GET /_apps/lab-it";
    assert_eq!(
        of,
        ["GET /_apps", look, &image, "PUT /_apps/lab-it", look, look]
    );
    assert_eq!(asked[2].body, b"an app bramble-source");
    assert_eq!(asked[2].hash, hash);
    let app = String::from_utf8(asked[3].body.clone()).unwrap();
    assert!(
        app.contains(&format!("\"image\": \"sha256:{hash}\"")) && app.contains("\"replicas\": 1,")
    );
}

#[test]
fn what_the_box_refuses_is_said_in_its_words() {
    let at = place("refused");
    fs::write(at.join("it.wasm"), "an app").unwrap();
    let node = Server::new(|asked, _| match &*asked.line {
        "GET /_apps" => says(200, ALONE),
        line if line.starts_with("PUT /_images/") => {
            let head = "bramble-refused: too large for\\x20this box\r\n".to_owned();
            (413, head, Vec::new())
        }
        "GET /_apps/lab-theirs" => says(403, "<Error><Message>not one of yours</Message></Error>"),
        _ => says(404, ""),
    });
    let mut deploy = at_box("deploy", &at, &node);
    let (code, out, err) = ran(deploy.arg("it.wasm"));
    assert_eq!((code, &*out), (1, ""));
    assert_eq!(
        err,
        "deploy: the box does not take it: too large for this box\n"
    );
    lines(&node);
    // Somebody else's app: known before anything is sent.
    let (code, _, err) = ran(deploy.arg("theirs"));
    assert_eq!((code, &*err), (1, "deploy: not one of yours\n"));
    assert_eq!(lines(&node), ["GET /_apps", "GET /_apps/lab-theirs"]);
    let (code, _, err) = ran(at_box("deploy", &at, &node).args(["it.wasm", "No Name"]));
    assert_eq!(code, 2);
    assert_eq!(
        err,
        "deploy: an app's name is small letters, digits and -, not No Name\n"
    );
}

#[test]
fn one_that_does_not_start_is_taken_back() {
    let at = place("back");
    fs::write(at.join("it.wasm"), "an app").unwrap();
    // One that ran before: the version before it is put back.
    let of = |old: &'static str| {
        move |asked: &Asked, before: usize| match &*asked.line {
            "GET /_apps" => says(200, ALONE),
            "GET /_apps/lab-it" if before == 0 && old.is_empty() => says(404, ""),
            "GET /_apps/lab-it" if before == 0 => says(200, old),
            "GET /_apps/lab-it" => says(
                200,
                "app name=lab-it cannot-run=yes why=no\\x20such\\x20world\n",
            ),
            _ => says(200, ""),
        }
    };
    let node = Server::new(of("app name=lab-it image=sha256:older ready=a\n"));
    let (code, out, err) = ran(at_box("deploy", &at, &node).arg("it.wasm"));
    assert_eq!((code, &*out), (1, ""));
    assert_eq!(
        err,
        "deploy: lab-it does not start: no such world\ndeploy: the version before it runs on: http://lab-it.localhost:8023/\n"
    );
    let last = node.asked().pop_back().unwrap();
    assert_eq!(last.line, "PUT /_apps/lab-it");
    assert!(
        String::from_utf8(last.body)
            .unwrap()
            .contains("sha256:older")
    );
    // A new one: nothing of it stays.
    let node = Server::new(of(""));
    let (code, _, err) = ran(at_box("deploy", &at, &node).arg("it.wasm"));
    assert_eq!(
        (code, &*err),
        (1, "deploy: lab-it does not start: no such world\n")
    );
    assert_eq!(lines(&node).pop().unwrap(), "DELETE /_apps/lab-it");
}

#[test]
fn a_box_that_is_not_there_is_said() {
    let at = place("away");
    let (code, _, err) = ran(&mut as_named("apps", &at));
    assert_eq!(code, 69);
    assert!(
        err.starts_with("apps: no answer from the box: curl: (7)"),
        "{err}"
    );
}

#[test]
fn what_is_deployed_is_listed_given_back_and_removed() {
    let at = place("listed");
    let node = Server::new(|asked, _| match &*asked.line {
        "GET /_apps" => says(
            200,
            "apps boxes=1 prefix=lab- made=2/20 page-port=8023\napp name=lab-a ready=1\napp name=lab-b ready=0 why=it\\x20ended\n",
        ),
        "DELETE /_apps/lab-my-a" => says(204, ""),
        _ => says(404, "app refused=no-such-app"),
    });
    let (code, out, _) = ran(&mut at_box("apps", &at, &node));
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "lab-a  http://lab-a.localhost:8023/  runs  http://workbench.localhost:8023/apps/lab-a.wasm\nlab-b  http://lab-b.localhost:8023/  does not run: it ended  http://workbench.localhost:8023/apps/lab-b.wasm\n"
    );
    let (code, _, err) = ran(at_box("remove", &at, &node).arg("my_a"));
    assert_eq!(
        (code, &*err),
        (0, "remove: lab-my-a is gone; what it stored stays\n")
    );
    let (code, _, err) = ran(at_box("source-of", &at, &node).arg("c"));
    assert_eq!((code, &*err), (1, "source-of: no-such-app\n"));
    let (code, _, err) = ran(&mut at_box("remove", &at, &node));
    assert_eq!((code, &*err), (2, "remove: which? `apps` lists them\n"));
    let node = Server::new(|_, _| says(200, ALONE));
    let (_, out, err) = ran(&mut at_box("apps", &at, &node));
    assert_eq!((&*out, &*err), ("", "apps: none yet, of 20\n"));
}

/// An environment that builds: it is asked with the project's files, and its app fetched by the same key.
fn builds(asked: &Asked, _: usize) -> Answer {
    let (_, path) = asked.line.split_once(' ').unwrap();
    match path.split('/').nth(2).unwrap() {
        "build" | "page" => says(200, "making it\nexit 0\n"),
        "test" => says(200, "one failed\nexit 3\n"),
        "check" => says(200, "it begins and\n"),
        "guide" => says(200, "Write it so.\nexit 0\n"),
        "app" => {
            let tag = format!("ETag: \"sha256:{}\"\r\n", "ab".repeat(32));
            (200, tag, b"\0asm made".to_vec())
        }
        _ => says(404, ""),
    }
}

#[test]
fn a_project_is_sent_and_what_is_made_of_it_comes_back() {
    let at = place("dev");
    let there = Server::new(builds);
    environment(&at, there.port);
    let project = project(&at);
    fs::write(at.join(".devenv-id"), "0123456789abcdef\n").unwrap();
    let hash = "ab".repeat(32);

    let (code, out, err) = ran(as_named("dev", &at).current_dir(project.join("src")).args([
        "build",
        "-o",
        "mine.wasm",
    ]));
    let made = project.join("src/mine.wasm");
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        out,
        format!("making it\n{}: 9 bytes, sha256:{hash}\n", made.display())
    );
    assert_eq!(fs::read(&made).unwrap(), b"\0asm made");
    let asked = there.asked();
    // The key an environment has kept this folder by since before this program: by name, home and place.
    let of = at.join("of");
    fs::write(&of, format!("0123456789abcdef {}\n", project.display())).unwrap();
    let key = format!("the-shop.{}", &hash_of(&of)[..12]);
    assert_eq!(
        asked[0].line.trim_end_matches('?'),
        format!("POST /dev/build/{key}")
    );
    assert_eq!(asked[1].line, format!("GET /dev/app/{key}"));
    // What was sent: the project but what is hidden and what was made, in base64.
    fs::write(at.join("sent"), &asked[0].body).unwrap();
    let list = ran(Command::new("sh")
        .args(["-c", "base64 -d < sent | tar -tf -"])
        .current_dir(&at));
    assert_eq!(list.1, "./app.txt\n./src/a.txt\n");

    let (code, out, _) = ran(as_named("dev", &at)
        .current_dir(&project)
        .args(["test", "a b/c"]));
    assert_eq!((code, &*out), (3, "one failed\n"));
    assert_eq!(
        there.asked()[0].line,
        format!("POST /dev/test/{key}?a%20b%2Fc")
    );
    // Its last words are missing: said, and not taken for a yes.
    let (code, out, err) = ran(as_named("dev", &at).current_dir(&project).arg("check"));
    assert_eq!((code, &*out), (69, "it begins and\n"));
    assert!(
        err.starts_with("dev: localhost stopped before it was done"),
        "{err}"
    );
    let (code, _, err) = ran(as_named("dev", &at).current_dir(&project).arg("fly"));
    assert_eq!(
        (code, &*err),
        (2, "dev: check, test, build, source or guide, not fly\n")
    );
}

#[test]
fn what_is_here_is_said_and_what_is_not() {
    let at = place("here");
    let none = "no development environment is beside this workbench; the box's owner installs one: brambled ctl <box dir> devenv add <file.wasm>";
    let (code, _, err) = ran(&mut as_named("dev", &at));
    assert_eq!((code, err), (69, format!("dev: {none}\n")));
    let there = Server::new(builds);
    environment(&at, there.port);
    let project = project(&at);
    let (code, out, _) = ran(as_named("dev", &at).current_dir(&project));
    assert_eq!(code, 0);
    assert_eq!(
        out,
        format!(
            "localhost 0.1: Made-up apps\n    a project is a folder with app.txt; check test build by `dev`\n    dev -e localhost guide app: how it is written\n    dev -e localhost guide view: how what draws is written\nhere: the-shop, a project of localhost's in {}\n",
            project.display()
        )
    );
    // By its own name, and the only one there needs none.
    let (_, out, _) = ran(as_named("localhost", &at)
        .current_dir(&project)
        .args(["which"]));
    assert_eq!(out, "localhost the-shop\n");
    let (code, out, _) = ran(as_named("dev", &at).args(["guide", "app"]));
    assert_eq!((code, &*out), (0, "Write it so.\n"));
    assert_eq!(there.asked()[0].line, "GET /dev/guide/-?app");
    let (code, _, err) = ran(as_named("dev", &at).args(["-e", "other", "guide"]));
    assert_eq!(
        (code, &*err),
        (69, "dev: no environment other here; there is: localhost\n")
    );
    let (code, _, err) = ran(as_named("dev", &at).arg("test"));
    assert_eq!(code, 2);
    assert_eq!(
        err,
        "dev: this folder and those above it hold no project; one has at its top: app.txt (localhost)\n"
    );
    let (code, _, err) = ran(&mut as_named("nobody", &at));
    assert_eq!((code, &*err), (2, "bramble-bench: no command nobody\n"));
}

/// A view with a page around it: a device of its own, with the view whole in it.
const PAGED: &[u8] = b"\0asm wasmnet:link/port, wasi:webgpu/webgpu, bramble:screen/view@0.1.0";
/// What `deploy` ends with then.
const BOTH: &str = "deploy: as a file, without its source, for another device: http://workbench.localhost:8023/apps/lab-the-shop.wasm\n\
    deploy: natively: Open on its card in Bramble, on any device of the mesh, from Bramble 0.14.0 on\n\
    deploy: natively on a device outside the mesh, this file opened with Bramble: http://lab-the-shop.localhost:8023/view.wasm\n\
    deploy: in a browser, on the device that has this box:\n";

fn paged() -> Answer {
    let tag = format!("ETag: \"sha256:{}\"\r\n", "ab".repeat(32));
    (200, tag, PAGED.to_vec())
}

/// A box that takes the-shop.
fn takes(asked: &Asked, before: usize) -> Answer {
    match &*asked.line {
        "GET /_apps" => says(200, "apps boxes=3 prefix=lab- made=0/20 page-port=8023\n"),
        "GET /_apps/lab-the-shop" if before == 0 => says(404, ""),
        "GET /_apps/lab-the-shop" => says(200, "app name=lab-the-shop ready=a,b placed=a,b\n"),
        _ => says(200, ""),
    }
}

/// An environment whose `build` puts the page around a view itself: `deploy` still says both ways, and of an
/// app that answers with pages neither.
#[test]
fn a_view_that_was_built_with_its_page_is_said_to_open_both_ways() {
    for view in [true, false] {
        let at = place(if view { "view-paged" } else { "pages" });
        let there = Server::new(
            move |asked, n| match asked.line.contains("/app/the-shop.") {
                true if view => paged(),
                _ => builds(asked, n),
            },
        );
        environment(&at, there.port);
        let project = project(&at);
        let node = Server::new(takes);
        let (code, _, err) = ran(at_box("deploy", &at, &node)
            .current_dir(&project)
            .args(["--no-source"]));
        assert_eq!((code, err.ends_with(BOTH)), (0, view), "{err}");
        assert_eq!(err.contains("natively"), view, "{err}");
        assert!(!there.asked().iter().any(|a| a.line.contains("/page/")));
    }
}

#[test]
fn a_folder_is_built_and_a_view_gets_its_page_before_it_goes() {
    let at = place("folder");
    let there = Server::new(|asked, n| match asked.line.contains("/app/the-shop.") {
        true => says(200, "\0asm wasi:webgpu/webgpu"),
        false if asked.line.contains("/app/paged.") => paged(),
        false => builds(asked, n),
    });
    environment(&at, there.port);
    let project = project(&at);
    let node = Server::new(takes);
    let (code, out, err) = ran(at_box("deploy", &at, &node)
        .current_dir(&project)
        .args(["--no-source"]));
    assert_eq!(
        (code, &*out),
        (0, "http://lab-the-shop.localhost:8023/\n"),
        "{err}"
    );
    assert!(err.ends_with(BOTH) && err.contains("making it\n"), "{err}");
    let asked = there.asked();
    assert!(
        asked[0].line.starts_with("POST /dev/build/the-shop.")
            && asked[0].line.ends_with("?--no-source")
    );
    assert!(asked[2].line.starts_with("POST /dev/page/paged."));
    let asked = node.asked();
    assert_eq!(asked[2].line, format!("PUT /_images/{}", "ab".repeat(32)));
    assert_eq!(asked[2].body, PAGED);
    assert!(
        String::from_utf8(asked[3].body.clone())
            .unwrap()
            .contains("\"replicas\": 2,")
    );
    // No environment has a program for this machine that reads what is in it.
    let (code, _, err) = ran(at_box("source-of", &at, &node)
        .current_dir(&project)
        .arg("the-shop"));
    assert_eq!(code, 69);
    assert!(err.ends_with("dev: no environment here has a program for this machine that reads the text in an app\n"), "{err}");
}

#[test]
fn who_records_says_that_it_can() {
    let at = place("records");
    let (code, out, _) = ran(as_named("arecord", &at).arg("--version"));
    assert_eq!((code, &*out), (0, "arecord: the workbench's own\n"));
    let (code, _, err) = ran(as_named("rec", &at).arg("-l"));
    assert_eq!(code, 1);
    assert!(
        err.starts_with("rec: only records, 16-bit samples"),
        "{err}"
    );
}
