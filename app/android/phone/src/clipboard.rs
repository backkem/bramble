//! The clipboard, through Android's `ClipboardManager`: this phone's id written to it on a press of its copy
//! button, and its text read on "Enter from clipboard", on the tap only and never otherwise, and
//! cleared right after. Android gives an app the clipboard only while it is in front, which it is when its button is tapped.

#![forbid(unsafe_code)]

use framework::android::app::Activity;
use framework::android::content::{ClipData, ClipboardManager, Context};
use framework::java::lang::CharSequence;
use jrt::{Env, Error, JString, Object};

/// The clip's label.
const LABEL: &str = "Bramble node id";

fn manager<'l>(
    env: &mut Env<'l>,
    activity: &Activity,
) -> Result<jrt::Local<'l, ClipboardManager>, Error<'l>> {
    let context: &Context = activity;
    context
        .get_system_service_class::<ClipboardManager>(env)?
        .ok_or_else(|| Error::Null("getSystemService(ClipboardManager.class)".into()))
}

/// Puts `text` on the clipboard, as plain text.
pub fn copy<'l>(env: &mut Env<'l>, activity: &Activity, text: &str) -> Result<(), Error<'l>> {
    let manager = manager(env, activity)?;
    let label = JString::new(env, LABEL)?;
    let text = JString::new(env, text)?;
    let clip = ClipData::new_plain_text(env, Some(jrt::up(&*label)), Some(jrt::up(&*text)))?
        .ok_or_else(|| Error::Null("ClipData.newPlainText".into()))?;
    manager.set_primary_clip(env, &clip)
}

/// Leaves the clipboard empty. Called once what lets the box into a mesh was read, whatever it was: an owner's
/// meeting line and a code both hold a secret (decisions 0089 and 0090).
pub fn clear<'l>(env: &mut Env<'l>, activity: &Activity) -> Result<(), Error<'l>> {
    manager(env, activity)?.clear_primary_clip(env)
}

/// The clipboard's text: its first item's, or `None` if it holds no text.
pub fn read<'l>(env: &mut Env<'l>, activity: &Activity) -> Result<Option<String>, Error<'l>> {
    let manager = manager(env, activity)?;
    let Some(clip) = manager.get_primary_clip(env)? else {
        return Ok(None);
    };
    if clip.get_item_count(env)? < 1 {
        return Ok(None);
    }
    let Some(item) = clip.get_item_at(env, 0)? else {
        return Ok(None);
    };
    let Some(text) = item.get_text(env)? else {
        return Ok(None);
    };
    let text: &CharSequence = &text;
    let object: &Object = jrt::up(text);
    match object.to_string(env)? {
        Some(s) => s.to_rust(env).map(Some),
        None => Ok(None),
    }
}
