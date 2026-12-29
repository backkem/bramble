//! Which network the phone uses now, through Android's `ConnectivityManager`: read when a call by a code came
//! to no link, for what is said then, and never otherwise.

#![forbid(unsafe_code)]
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

#[cfg(target_os = "android")]
pub(crate) use android::now;

/// What a network goes over, as Android has it: a VPN and what is under it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Network {
    pub(crate) wifi: bool,
    pub(crate) cable: bool,
    pub(crate) mobile: bool,
    pub(crate) vpn: bool,
}

/// What Android tells of the phone's networks, for [`Network::read`].
pub(crate) trait Networks {
    /// One of them.
    type One;
    /// Why Android did not say.
    type Error;

    /// The one that what the app sends goes out by, if there is one.
    fn active(&mut self) -> Result<Option<Self::One>, Self::Error>;

    /// Whether `one` goes over `transport`.
    fn over(&mut self, one: &Self::One, transport: Transport) -> Result<bool, Self::Error>;
}

/// What a network may go over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Transport {
    Wifi,
    Cable,
    Mobile,
    Vpn,
}

impl Network {
    /// The network the phone uses, and no other it has beside that: with Wi-Fi calling on, Android keeps a
    /// tunnel of its own to the carrier, which is no VPN of the owner's and carries nothing of this app's.
    pub(crate) fn read<N: Networks>(networks: &mut N) -> Result<Option<Network>, N::Error> {
        let Some(active) = networks.active()? else {
            return Ok(None);
        };
        Ok(Some(Network {
            wifi: networks.over(&active, Transport::Wifi)?,
            cable: networks.over(&active, Transport::Cable)?,
            mobile: networks.over(&active, Transport::Mobile)?,
            vpn: networks.over(&active, Transport::Vpn)?,
        }))
    }
}

impl std::fmt::Display for Network {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let all = [
            (self.wifi, "Wi-Fi"),
            (self.cable, "a cable"),
            (self.mobile, "mobile data"),
            (self.vpn, "a VPN"),
        ];
        let on: Vec<&str> = all.iter().filter(|(on, _)| *on).map(|(_, w)| *w).collect();
        f.write_str(match &*on.join(" and ") {
            "" => "another network",
            on => on,
        })
    }
}

/// Why no link came: in the room's words as they come, and after those that find no way between the two, what
/// the room cannot know: the `network` the phone is on, and whether it may reach devices `near` it.
pub(crate) fn no_link(why: String, network: Option<Network>, near: bool) -> String {
    let known = match network.unwrap_or_default() {
        _ if !why.contains("cannot reach it") => return why,
        Network { vpn: true, .. } => "This phone's VPN is on",
        Network { mobile: true, .. } => "This phone is on mobile data",
        _ if !near => "This app may not reach nearby devices: allow that in Android's settings",
        _ => return why,
    };
    format!("{}. {known}", why.trim_end_matches('.'))
}

#[cfg(target_os = "android")]
mod android {
    use framework::android::app::Activity;
    use framework::android::content::Context;
    use framework::android::net::{ConnectivityManager, NetworkCapabilities};
    use jrt::{Env, Error, Local};
    use oxidroid_activity::{Priority, log};

    use super::{Network, Networks, Transport};

    /// The network Android gives this app; none when there is none, or Android does not say.
    pub(crate) fn now(env: &mut Env<'_>, activity: &Activity) -> Option<Network> {
        let read = env.frame(16, |env| {
            Ok(read(env, activity).map_err(|e| e.describe(env)))
        });
        match read.unwrap_or_else(|e| Err(e.to_string())) {
            Ok(network) => network,
            Err(e) => {
                log(Priority::Warn, &format!("the network was not read: {e}"));
                None
            }
        }
    }

    /// Android's say on the phone's networks.
    struct Android<'a, 'l> {
        env: &'a mut Env<'l>,
        manager: Local<'l, ConnectivityManager>,
    }

    impl<'l> Networks for Android<'_, 'l> {
        type One = Local<'l, NetworkCapabilities>;
        type Error = Error<'l>;

        fn active(&mut self) -> Result<Option<Self::One>, Error<'l>> {
            let Some(network) = self.manager.get_active_network(self.env)? else {
                return Ok(None);
            };
            self.manager
                .get_network_capabilities(self.env, Some(&network))
        }

        fn over(&mut self, one: &Self::One, transport: Transport) -> Result<bool, Error<'l>> {
            let transport = match transport {
                Transport::Wifi => NetworkCapabilities::TRANSPORT_WIFI,
                Transport::Cable => NetworkCapabilities::TRANSPORT_ETHERNET,
                Transport::Mobile => NetworkCapabilities::TRANSPORT_CELLULAR,
                Transport::Vpn => NetworkCapabilities::TRANSPORT_VPN,
            };
            one.has_transport(self.env, transport)
        }
    }

    fn read<'l>(env: &mut Env<'l>, activity: &Activity) -> Result<Option<Network>, Error<'l>> {
        let context: &Context = activity;
        let manager = context
            .get_system_service_class::<ConnectivityManager>(env)?
            .ok_or_else(|| Error::Null("getSystemService(ConnectivityManager.class)".into()))?;
        Network::read(&mut Android { env, manager })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_WAY: &str = "the computer answered, but this phone cannot reach it. Make a new code";

    #[test]
    fn what_the_phone_knows_of_no_link_is_said_after_the_rooms_words() {
        let wifi = Network {
            wifi: true,
            ..Network::default()
        };
        let mobile = Network {
            mobile: true,
            ..Network::default()
        };
        let vpn = Network { vpn: true, ..wifi };
        let says = |network, near| no_link(NO_WAY.into(), network, near);
        assert_eq!(says(Some(wifi), true), NO_WAY);
        assert_eq!(says(None, true), NO_WAY);
        for (network, near, more) in [
            (wifi, false, "This app may not reach nearby devices"),
            (mobile, false, "This phone is on mobile data"),
            (vpn, false, "This phone's VPN is on"),
        ] {
            let said = says(Some(network), near);
            assert!(said.starts_with(&format!("{NO_WAY}. {more}")), "{said}");
        }
        // Anything else that ended it stands alone, whatever the network is.
        for why in [
            "this device's clock is 8 min behind",
            "the owner's side closed",
        ] {
            assert_eq!(no_link(why.into(), Some(vpn), false), why);
        }
        let words: Vec<String> = [wifi, vpn, Network::default()]
            .iter()
            .map(Network::to_string)
            .collect();
        assert_eq!(words, ["Wi-Fi", "Wi-Fi and a VPN", "another network"]);
    }

    /// The networks of a phone, by what each goes over, and which it uses.
    struct Has(Vec<&'static [Transport]>, Option<usize>);

    impl Networks for Has {
        type One = usize;
        type Error = ();
        fn active(&mut self) -> Result<Option<usize>, ()> {
            Ok(self.1)
        }
        fn over(&mut self, one: &usize, transport: Transport) -> Result<bool, ()> {
            Ok(self.0[*one].contains(&transport))
        }
    }

    #[test]
    fn a_tunnel_beside_the_network_in_use_is_no_vpn() {
        use Transport::{Mobile, Vpn, Wifi};
        let says = |networks, active| {
            let on = Network::read(&mut Has(networks, active)).unwrap();
            (
                on.map(|on| on.to_string()),
                no_link(NO_WAY.into(), on, true),
            )
        };
        // Wi-Fi calling: the carrier's tunnel, whatever Android has it go over.
        for tunnel in [&[Vpn][..], &[Mobile, Vpn], &[Wifi, Vpn], &[Mobile]] {
            let (on, words) = says(vec![&[Wifi], tunnel], Some(0));
            assert_eq!((on.as_deref(), &*words), (Some("Wi-Fi"), NO_WAY));
        }
        let (_, words) = says(vec![&[Mobile], &[Vpn]], Some(0));
        assert!(words.contains("mobile data"), "{words}");
        // A VPN of the owner's is the network in use.
        let (on, words) = says(vec![&[Wifi], &[Wifi, Vpn]], Some(1));
        assert_eq!(on.as_deref(), Some("Wi-Fi and a VPN"));
        assert!(words.ends_with("VPN is on"), "{words}");
        assert_eq!(says(vec![&[Wifi]], None), (None, NO_WAY.into()));
    }
}
