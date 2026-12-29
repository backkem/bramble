//! How the engine is set on the phone. `../make` compiles with the same: machine code made with other settings is
//! refused by the engine that loads it.

use bramble_screen_host::Config;

/// The host's own settings, without two tables an app of Android's has no use for: how its code is unwound, which the
/// app registers none of, and where in the component each instruction is from.
pub fn config() -> Config {
    let mut config = bramble_screen_host::config();
    config.native_unwind_info(false).generate_address_map(false);
    config
}
