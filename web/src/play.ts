// The playground, behind the banner's button: the boxes start with the page, so they are there the moment it is
// pressed. `#playground` opens it, so a link can lead straight to it, a page loaded again stays in it, and Back
// leads to the banner.

const PLACE = '#playground';

/** Shows it in the banner's place. */
export function showPlayground(): void {
  document.body.dataset['play'] = 'on';
}

/** Loads the page again, in the playground. */
export function againInPlayground(): void {
  history.replaceState(history.state, '', PLACE);
  location.reload();
}

/** Wires the address. */
export function playground(): void {
  const follow = (): void => {
    if (location.hash === PLACE) showPlayground();
    // Back to the page as it was opened; another place of the page (`#home`) changes nothing here.
    else if (location.hash === '') delete document.body.dataset['play'];
  };
  follow();
  addEventListener('hashchange', () => {
    const was = document.body.dataset['play'];
    follow();
    // The button is gone: whoever reads by keyboard or ear goes on where it led.
    if (!was && document.body.dataset['play']) document.getElementById('mesh')!.focus({ preventScroll: true });
  });
}
