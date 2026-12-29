//! The phone's name asked of its owner, in a dialog of Android's own: that has the phone's keyboard, and the
//! app's screens have none.

#![forbid(unsafe_code)]

use framework::android::app::{Activity, AlertDialogBuilder};
use framework::android::content::{Context, DialogInterfaceOnClickListenerRust};
use framework::android::widget::EditText;
use framework::java::lang::CharSequence;
use jrt::{Env, Error, Global, JString, Local, Object};

use crate::phone;

/// Asks for it, `typed` in the field, and says `why` that was no name if it was one before. On the main thread.
pub(crate) fn asks<'l>(
    env: &mut Env<'l>,
    activity: &Activity,
    typed: &str,
    why: Option<&str>,
) -> Result<(), Error<'l>> {
    let context: &Context = activity;
    let field = EditText::new(env, Some(context))?;
    field.set_single_line(env)?;
    let (typed, model) = (
        JString::new(env, typed)?,
        JString::new(env, &phone::model())?,
    );
    field.set_text(env, Some(jrt::up(&*typed)))?;
    // What it is called with the field left empty.
    field.set_hint(env, Some(jrt::up(&*model)))?;
    field.select_all(env)?;

    let (kept, its) = (Global::new(env, &*field)?, Global::new(env, activity)?);
    let saves = DialogInterfaceOnClickListenerRust::from_fn(env, move |env, _dialog, _which| {
        let typed = text(env, &kept)?;
        match phone::home().and_then(|home| home.renames(&typed)) {
            Ok(()) => Ok(()),
            Err(why) => asks(env, &its, &typed, Some(&why)),
        }
    })?;
    let builder = AlertDialogBuilder::new(env, Some(context))?;
    let words = |env: &mut Env<'l>, text: &str| -> Result<Local<'l, JString>, Error<'l>> {
        JString::new(env, text)
    };
    let (title, save, cancel) = (
        words(env, "This phone's name")?,
        words(env, "Save")?,
        words(env, "Cancel")?,
    );
    builder.set_title(env, Some(jrt::up(&*title)))?;
    if let Some(why) = why {
        let why = words(env, why)?;
        builder.set_message(env, Some(jrt::up(&*why)))?;
    }
    builder.set_view(env, Some(jrt::up(&*field)))?;
    builder.set_positive_button(env, Some(jrt::up(&*save)), Some(&saves))?;
    builder.set_negative_button(env, Some(jrt::up(&*cancel)), None)?;
    let dialog = builder.create(env)?;
    dialog.map_or(Ok(()), |dialog| dialog.show(env))
}

fn text<'l>(env: &mut Env<'l>, field: &EditText) -> Result<String, Error<'l>> {
    let Some(text) = field.get_text(env)? else {
        return Ok(String::new());
    };
    let text: &CharSequence = &text;
    let object: &Object = jrt::up(text);
    match object.to_string(env)? {
        Some(text) => text.to_rust(env),
        None => Ok(String::new()),
    }
}
