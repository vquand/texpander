//! `texpander clip-serve` (TEX-24): hold the clipboard with a rich text snippet as HTML and as
//! plain text, for the shell extension to paste. GNOME Shell extensions can offer only one type at
//! a time, so this X11 client (on GNOME's Xwayland) owns the clipboard instead, and GNOME passes
//! every type on to Wayland apps. Each app takes the type it wants: a mail editor the HTML, a
//! terminal the text.
//!
//! It reads `{"text": "...", "html": "..."}` on stdin, takes the clipboard, prints `ready`, and
//! answers requests until another program takes the clipboard (the extension putting the old
//! clipboard back) or a minute has passed.

use std::io::{Read, Write};
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask, PropMode,
    SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, SelectionRequestEvent, WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;

/// Larger text is refused, so a reply always fits one X request; the extension pastes plain text
/// then.
pub const MAX_BYTES: usize = 200 * 1024;
/// It gives up the clipboard after this long even if nobody takes it.
const LIFETIME: Duration = Duration::from_secs(60);

/// What is offered for each type: HTML (with its charset, which browsers otherwise guess) or text.
struct Offer {
    text: Vec<u8>,
    html: Vec<u8>,
}

struct Atoms {
    clipboard: Atom,
    targets: Atom,
    timestamp: Atom,
    html: Atom,
    utf8: Atom,
    plain_utf8: Atom,
    plain: Atom,
}

pub fn run() -> Result<(), String> {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).map_err(|e| format!("stdin: {e}"))?;
    let v: serde_json::Value = serde_json::from_str(&input).map_err(|e| format!("stdin is not JSON: {e}"))?;
    let (Some(text), Some(html)) = (v["text"].as_str(), v["html"].as_str()) else {
        return Err("stdin needs \"text\" and \"html\"".into());
    };
    let offer = Offer { text: text.as_bytes().to_vec(), html: format!("<meta charset=\"utf-8\">{html}").into_bytes() };
    if offer.text.len() > MAX_BYTES || offer.html.len() > MAX_BYTES {
        return Err(format!("larger than {} KiB", MAX_BYTES / 1024));
    }
    std::thread::spawn(|| {
        std::thread::sleep(LIFETIME);
        std::process::exit(0);
    });
    serve(&offer).map_err(|e| format!("X11: {e}"))
}

fn serve(offer: &Offer) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let intern = |name: &str| -> Result<Atom, Box<dyn std::error::Error>> {
        Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
    };
    let atoms = Atoms {
        clipboard: intern("CLIPBOARD")?,
        targets: intern("TARGETS")?,
        timestamp: intern("TIMESTAMP")?,
        html: intern("text/html")?,
        utf8: intern("UTF8_STRING")?,
        plain_utf8: intern("text/plain;charset=utf-8")?,
        plain: intern("text/plain")?,
    };
    let win = conn.generate_id()?;
    conn.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        win,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        x11rb::COPY_FROM_PARENT,
        &CreateWindowAux::new(),
    )?;
    // The clipboard must be taken at a real server time: an empty property change gives one.
    conn.change_window_attributes(win, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
    conn.change_property8(PropMode::APPEND, win, atoms.timestamp, AtomEnum::INTEGER, &[])?;
    conn.flush()?;
    let time = loop {
        if let Event::PropertyNotify(e) = conn.wait_for_event()? {
            break e.time;
        }
    };
    conn.set_selection_owner(win, atoms.clipboard, time)?;
    if conn.get_selection_owner(atoms.clipboard)?.reply()?.owner != win {
        return Err("could not take the clipboard".into());
    }
    let mut out = std::io::stdout();
    writeln!(out, "ready")?;
    out.flush()?;
    loop {
        match conn.wait_for_event()? {
            Event::SelectionRequest(req) => answer(&conn, &atoms, offer, time, &req)?,
            Event::SelectionClear(_) => return Ok(()), // someone else has the clipboard now
            _ => {}
        }
    }
}

/// Give the requested type, or refuse it, as ICCCM says.
fn answer(
    conn: &impl Connection,
    a: &Atoms,
    offer: &Offer,
    time: u32,
    req: &SelectionRequestEvent,
) -> Result<(), Box<dyn std::error::Error>> {
    // A property of None comes from old clients: the target names the property then.
    let property = if req.property == u32::from(AtomEnum::NONE) { req.target } else { req.property };
    let t = req.target;
    let given = if req.selection != a.clipboard || (req.time != 0 && req.time < time) {
        false
    } else if t == a.targets {
        let list = [a.targets, a.timestamp, a.html, a.utf8, a.plain_utf8, a.plain];
        conn.change_property32(PropMode::REPLACE, req.requestor, property, AtomEnum::ATOM, &list)?;
        true
    } else if t == a.timestamp {
        conn.change_property32(PropMode::REPLACE, req.requestor, property, AtomEnum::INTEGER, &[time])?;
        true
    } else if t == a.html {
        conn.change_property8(PropMode::REPLACE, req.requestor, property, t, &offer.html)?;
        true
    } else if t == a.utf8 || t == a.plain_utf8 || t == a.plain {
        conn.change_property8(PropMode::REPLACE, req.requestor, property, t, &offer.text)?;
        true
    } else {
        false
    };
    let notify = SelectionNotifyEvent {
        response_type: SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: req.time,
        requestor: req.requestor,
        selection: req.selection,
        target: t,
        property: if given { property } else { AtomEnum::NONE.into() },
    };
    conn.send_event(false, req.requestor, EventMask::NO_EVENT, notify)?;
    conn.flush()?;
    Ok(())
}
