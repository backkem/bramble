//! `image <id> <addr> sha256:<hex> bytes=<n>` (decisions 0070 and 0072): the owner's image put
//! into the store from the `n` bytes that follow the line, as one object, `_images/<hex>`. The
//! device does it as the bytes arrive, a part at a time:
//!
//! 1. `HEAD /_images/<hex>`: is the image there already? If it is, it is not sent again; the
//!    bytes are still read and checked.
//! 2. Else one `PUT /_images/<hex>` with `x-bramble-wait: safe`, stating the name as the body's
//!    SHA-256, its body sent as stdin gives it. The node takes there only the bytes the name
//!    names, so bytes that are not it are refused at their end and nothing is stored.
//! 3. The bytes are hashed as they are read: after the last, the answer says whether they were
//!    the name's.
//!
//! Signed with the signature the line gives (`date=`, `auth=`), made by a tool that holds the
//! owner key, or else with the device's own key. One `response` line says what happened (see
//! [`Upload::line`]).

use sha2::{Digest, Sha256};

use bramble_apps::ImageRef;

use crate::{Command, Response, Verb, event_line, hex, s3_code};

/// An `image` command under way: what it has read and put, and what its answer says. The glue
/// makes the requests it asks for and hands each outcome back, and every part it reads.
pub struct Upload {
    command: Command,
    name: ImageRef,
    size: u64,
    hasher: Sha256,
    /// The bytes read so far.
    read: u64,
    /// The image was there before anything was put.
    present: bool,
    /// The `PUT` was answered `200` or `202`.
    put: bool,
    /// It was answered `202`: stored, the wait over before it was safe.
    stored: bool,
    /// The whole's SHA-256, once every byte is read.
    whole: Option<[u8; 32]>,
    /// Why it failed, if it did, and the S3 error code of the answer that said so.
    failed: Option<String>,
    code: Option<String>,
}

impl Upload {
    /// The upload an `image` command asks for; `None` for any other command.
    pub fn new(command: &Command) -> Option<Upload> {
        let (name, size) = command.image.clone()?;
        Some(Upload {
            command: command.clone(),
            name,
            size,
            hasher: Sha256::new(),
            read: 0,
            present: false,
            put: false,
            stored: false,
            whole: None,
            failed: None,
            code: None,
        })
    }

    /// The first request: `HEAD` of the image.
    pub fn head(&self) -> Command {
        let mut c = self.command.clone();
        c.verb = Verb::Head;
        c.image = None;
        c.given = None;
        c.framed = false;
        c
    }

    /// The `HEAD`'s outcome: `200`, the image is there; `404`, it is not; anything else fails.
    pub fn headed(&mut self, outcome: &Result<Response, String>) {
        match outcome {
            Ok(r) if r.status == 200 => self.present = true,
            Ok(r) if r.status == 404 => {}
            Ok(r) => self.fail(format!("head-status-{}", r.status)),
            Err(why) => self.fail(format!("head-{why}")),
        }
    }

    /// The `PUT` to make, its body to follow from stdin: `None` if the image is there already
    /// or the upload failed.
    pub fn put(&self) -> Option<Command> {
        if self.present || self.failed.is_some() {
            return None;
        }
        let mut name = [0u8; 32];
        for (byte, pair) in name.iter_mut().zip(self.name.hex().as_bytes().chunks(2)) {
            let digits = std::str::from_utf8(pair).ok()?;
            *byte = u8::from_str_radix(digits, 16).ok()?;
        }
        let mut c = self.command.clone();
        c.verb = Verb::Put;
        c.image = None;
        c.body = None;
        c.wait = Some(None);
        c.content_type = None;
        c.stream = Some((name, self.size));
        Some(c)
    }

    /// Whether the rest of the bytes is still to be read: the image was there and nothing
    /// failed, so the bytes are read only to say whether they are its.
    pub fn reads_on(&self) -> bool {
        self.present && self.failed.is_none()
    }

    /// The next part read: hashed into the whole.
    pub fn part(&mut self, bytes: &[u8]) {
        self.read = self.read.saturating_add(bytes.len() as u64);
        self.hasher.update(bytes);
        if self.read >= self.size && self.whole.is_none() {
            self.whole = Some(std::mem::take(&mut self.hasher).finalize().into());
        }
    }

    /// The `PUT`'s outcome: `200`, and `202` (stored, not yet safe: a mesh of one box is never
    /// safe), put it; anything else fails, with the S3 code.
    pub fn put_answer(&mut self, outcome: &Result<Response, String>) {
        match outcome {
            Ok(r) if r.status == 200 || r.status == 202 => {
                self.put = true;
                self.stored = r.status == 202;
            }
            Ok(r) => {
                self.code = s3_code(&r.body);
                self.fail(format!("put-status-{}", r.status));
            }
            Err(why) => self.fail(why.clone()),
        }
    }

    /// Stdin ended, or the sender stopped, before every byte came.
    pub fn short(&mut self) {
        self.fail("short".to_owned());
    }

    /// Every byte read: bytes that are not the name's are the failure, whatever else was said
    /// (the node refuses them for it).
    pub fn finish(&mut self) {
        if self.whole.is_some() && !self.verified() {
            self.failed = Some("mismatch".to_owned());
        } else if self.whole.is_none() {
            self.short();
        }
    }

    /// Every byte is read and they are the bytes the name names.
    fn verified(&self) -> bool {
        self.whole.is_some_and(|h| hex(&h) == self.name.hex())
    }

    fn fail(&mut self, why: String) {
        self.failed.get_or_insert(why);
    }

    /// The answer: `response id=<id> method=IMAGE path=/_images/<hex> size=<n> present=yes|no
    /// put=<0 or 1>`, then `status=200` (the image is put, or was there and these bytes are its)
    /// with, if it was put, `ack=safe`, or `ack=stored` if the wait ended before it was safe
    /// (`202`), or `failed=<why>` (`head-…`, `put-status-<n>` with `code`, `short`, `mismatch`, a
    /// connection's failure); then `hash`, the SHA-256 of the bytes read, `verified=yes|no`,
    /// whether that is the name, and `elapsed-us`.
    pub fn line(&self, elapsed_us: u64) -> String {
        let mut fields: Vec<(&str, String)> = vec![
            ("id", self.command.id.clone()),
            ("method", "IMAGE".to_owned()),
            ("path", self.command.path.clone()),
            ("size", self.size.to_string()),
            ("present", yes(self.present)),
            ("put", u8::from(self.put).to_string()),
        ];
        match &self.failed {
            Some(why) => {
                fields.push(("failed", why.clone()));
                if let Some(code) = &self.code {
                    fields.push(("code", code.clone()));
                }
            }
            None if self.put || self.present => {
                fields.push(("status", "200".to_owned()));
                if self.put {
                    let ack = if self.stored { "stored" } else { "safe" };
                    fields.push(("ack", ack.to_owned()));
                }
            }
            None => fields.push(("failed", "unfinished".to_owned())),
        }
        if let Some(h) = self.whole {
            fields.push(("hash", hex(&h)));
            fields.push(("verified", yes(self.verified())));
        }
        fields.push(("elapsed-us", elapsed_us.to_string()));
        event_line("response", &fields)
    }
}

fn yes(b: bool) -> String {
    if b { "yes" } else { "no" }.to_owned()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::{Input, PART, Reader, Rest, whole};

    fn answer(status: u16, body: &[u8]) -> Result<Response, String> {
        Ok(whole(status, BTreeMap::new(), body.to_vec()))
    }

    fn bytes(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 31 % 251) as u8).collect()
    }

    /// What a reader gives for `stdin` cut into chunks of `cut`, taken as the glue takes it:
    /// after each chunk, what it holds, until it holds nothing.
    fn read_all(stdin: &[u8], cut: usize) -> Vec<Input> {
        let mut reader = Reader::default();
        let mut got = Vec::new();
        for chunk in stdin.chunks(cut) {
            got.extend(reader.feed(chunk));
            while reader.holds() {
                got.extend(reader.feed(&[]));
            }
        }
        got
    }

    /// An image's bytes come a part at a time, the last shorter, whatever their size (no bound
    /// of the device's: past the old 16 MiB a line is taken); the lines after are read as lines.
    #[test]
    fn the_reader_cuts_an_image_into_parts() {
        let image = bytes(5 * PART as usize / 2);
        let name = ImageRef::of(&image);
        let line = format!("image i1 10.0.0.1:8080 {name} bytes={}", image.len());
        let mut stdin = format!("{line}\n").into_bytes();
        stdin.extend_from_slice(&image);
        stdin.extend_from_slice(b"get g 10.0.0.1:8080 /a\n");
        let part = PART as usize;
        let expected = vec![
            Input::Image(line.clone()),
            Input::Part(image[..part].to_vec(), false),
            Input::Part(image[part..2 * part].to_vec(), false),
            Input::Part(image[2 * part..].to_vec(), true),
            Input::Line("get g 10.0.0.1:8080 /a".to_owned()),
        ];
        for cut in [4096, 65_536, 1_000_003, stdin.len()] {
            assert_eq!(read_all(&stdin, cut), expected, "cut {cut}");
        }
        let huge = format!("image i 10.0.0.1:8080 {name} bytes={}", 5u64 << 40);
        let parsed = Command::parse(&huge).unwrap().unwrap();
        assert_eq!(parsed.image, Some((name.clone(), 5 << 40)));
        assert!(Command::parse(&format!("image i 10.0.0.1:8080 {name} bytes=0")).is_err());
        assert!(Command::parse(&format!("image i 10.0.0.1:8080 {name}")).is_err());
        assert!(Command::parse("image i 10.0.0.1:8080 sha256:ab bytes=3").is_err());
        assert!(Command::parse(&format!("image i box.local:8080 {name} bytes=3")).is_err());

        // A refused image line: its bytes are skipped once the reader is told.
        let mut stdin = b"image i 10.0.0.1:8080 sha256:ab bytes=5\n".to_vec();
        stdin.extend_from_slice(b"\n\n\n\n\nhead h 10.0.0.1:8080 /a\n");
        let mut reader = Reader::default();
        let first = reader.feed(&stdin);
        assert_eq!(
            first,
            vec![Input::Image(
                "image i 10.0.0.1:8080 sha256:ab bytes=5".to_owned()
            )]
        );
        reader.discard();
        assert_eq!(
            reader.feed(&[]),
            vec![Input::Line("head h 10.0.0.1:8080 /a".to_owned())]
        );
    }

    /// Framed bytes (decision 0072, part B): the same parts however the frames cut them; an
    /// empty line where a frame's length should be is a cut, and lines again; a body skipped
    /// skips frames until its last or a cut; an empty line among lines is nothing.
    #[test]
    fn framed_bytes_come_as_parts_and_an_empty_line_cuts_them() {
        let image = bytes(5 * PART as usize / 2);
        let name = ImageRef::of(&image);
        let line = format!("image i1 10.0.0.1:8080 {name} bytes={} framed", image.len());
        let mut stdin = format!("{line}\n").into_bytes();
        for frame in image.chunks(300_001) {
            stdin.extend(format!("{}\n", frame.len()).bytes());
            stdin.extend_from_slice(frame);
        }
        stdin.extend_from_slice(b"get g 10.0.0.1:8080 /a\n");
        let part = PART as usize;
        let expected = vec![
            Input::Image(line.clone()),
            Input::Part(image[..part].to_vec(), false),
            Input::Part(image[part..2 * part].to_vec(), false),
            Input::Part(image[2 * part..].to_vec(), true),
            Input::Line("get g 10.0.0.1:8080 /a".to_owned()),
        ];
        for cut in [7, 4096, 1_000_003, stdin.len()] {
            assert_eq!(read_all(&stdin, cut), expected, "cut {cut}");
        }
        // Cut after a frame and a half's worth: one part's bytes never come.
        let line = format!(
            "put p 10.0.0.1:8080 /b/k bytes=3000000 sha256={} framed",
            name.hex()
        );
        let mut stdin = format!("{line}\n1500000\n").into_bytes();
        stdin.extend(vec![1u8; 1_500_000]);
        stdin.extend_from_slice(b"\nhead h 10.0.0.1:8080 /a\n");
        let got = read_all(&stdin, 65_536);
        assert_eq!(
            got,
            vec![
                Input::Stream(line.clone()),
                Input::Part(vec![1u8; part], false),
                Input::Cut,
                Input::Line("head h 10.0.0.1:8080 /a".to_owned()),
            ]
        );
        // Skipped: its frames are read and dropped, up to the cut.
        let mut reader = Reader::default();
        let mut got = reader.feed(&stdin[..line.len() + 1]);
        reader.discard();
        got.extend(reader.feed(&stdin[line.len() + 1..]));
        while reader.holds() {
            got.extend(reader.feed(&[]));
        }
        assert_eq!(
            got,
            vec![
                Input::Stream(line),
                Input::Line("head h 10.0.0.1:8080 /a".to_owned()),
            ]
        );
        assert_eq!(
            read_all(b"\n\nhead h 10.0.0.1:8080 /a\n", 3),
            vec![
                Input::Line(String::new()),
                Input::Line(String::new()),
                Input::Line("head h 10.0.0.1:8080 /a".to_owned()),
            ]
        );
        assert_eq!(Command::parse(""), Ok(None));
    }

    fn upload(name: &ImageRef, size: usize, more: &str) -> Upload {
        let line = format!("image i1 10.0.0.1:8080 {name} bytes={size}{more}");
        Upload::new(&Command::parse(&line).unwrap().unwrap()).unwrap()
    }

    /// Bytes that are their name: one `PUT` `wait=safe` stating the name as their hash, its body
    /// from stdin; the answer says so. With a signature given, the head carries it as it is and
    /// signs nothing.
    #[test]
    fn an_image_is_one_put() {
        let image = bytes(5 * PART as usize / 2);
        let name = ImageRef::of(&image);
        let mut up = upload(&name, image.len(), "");
        let head = up.head();
        assert_eq!(
            (head.verb, head.path.as_str()),
            (Verb::Head, &*format!("/_images/{}", name.hex()))
        );
        up.headed(&answer(404, b""));
        let put = up.put().expect("a put");
        assert_eq!(put.path, format!("/_images/{}", name.hex()));
        assert_eq!(put.wait, Some(None));
        let (first, hash, rest) = put.outgoing();
        assert_eq!(hash.map(|h| hex(&h)), Some(name.hex().to_owned()));
        assert!(matches!(rest, Rest::Stdin(n) if n == image.len() as u64));
        let text = String::from_utf8(first).unwrap();
        assert!(text.contains(&format!("x-amz-content-sha256: {}\r\n", name.hex())));
        for part in image.chunks(PART as usize) {
            up.part(part);
        }
        up.put_answer(&answer(200, b""));
        up.finish();
        let line = up.line(7);
        assert!(line.starts_with(&format!(
            "response id=i1 method=IMAGE path=/_images/{} size={} present=no put=1 status=200 ack=safe hash={} verified=yes",
            name.hex(),
            image.len(),
            name.hex()
        )), "{line}");

        let signed = upload(
            &name,
            image.len(),
            " framed taken=16777216 timeout=700000 date=20261212T100000Z auth=BRAMBLE1-ED25519%20Credential=ab",
        );
        let put = signed.put().unwrap();
        assert!(put.framed && put.timeout == 700_000 && put.taken == Some(16 << 20));
        let (first, _, _) = put.outgoing();
        let text = String::from_utf8(first).unwrap();
        assert!(text.ends_with(&format!(
            "x-amz-date: 20261212T100000Z\r\nx-amz-content-sha256: {}\r\nauthorization: BRAMBLE1-ED25519 Credential=ab\r\n\r\n",
            name.hex()
        )), "{text}");
        assert_eq!(text.matches("x-amz-date").count(), 1);
    }

    /// Bytes that are not their name: the node refuses them and the answer says `mismatch`; an
    /// image already there is not sent again, and wrong bytes under its name are a mismatch too;
    /// bytes that end short are not an image.
    #[test]
    fn a_mismatch_is_said_and_a_present_image_is_not_sent() {
        let image = bytes(3 * PART as usize / 2);
        let other = ImageRef::of(b"another image");
        let mut up = upload(&other, image.len(), "");
        up.headed(&answer(404, b""));
        assert!(up.put().is_some());
        up.part(&image);
        up.put_answer(&answer(
            400,
            b"<Error><Code>XAmzContentSHA256Mismatch</Code></Error>",
        ));
        up.finish();
        let line = up.line(1);
        assert!(
            line.contains(" put=0 failed=mismatch code=XAmzContentSHA256Mismatch "),
            "{line}"
        );
        assert!(line.contains(" verified=no "), "{line}");

        let name = ImageRef::of(&image);
        let mut there = upload(&name, image.len(), "");
        there.headed(&answer(200, b""));
        assert!(there.put().is_none());
        there.part(&image);
        there.finish();
        assert!(
            there
                .line(1)
                .contains(" present=yes put=0 status=200 hash="),
            "{}",
            there.line(1)
        );
        let mut wrong = upload(&name, image.len(), "");
        wrong.headed(&answer(200, b""));
        wrong.part(&bytes(image.len() + 1)[1..]);
        wrong.finish();
        assert!(wrong.line(1).contains(" failed=mismatch "));

        let mut short = upload(&name, image.len(), "");
        short.headed(&answer(404, b""));
        short.part(&image[..10]);
        short.put_answer(&Err("short".to_owned()));
        short.finish();
        assert!(
            short.line(1).contains(" failed=short "),
            "{}",
            short.line(1)
        );
    }
}
