// Runs in every page before its own scripts. Reports DOM changes and disables animations.
(() => {
  // Taken early so pages that wrap or silence console cannot break the signal.
  const log = console.log.bind(console), now = performance.now.bind(performance);
  const state = { last: now(), changes: 0 };
  Object.defineProperty(window, "__sdocState", { value: state, configurable: true });
  let timer = 0, first = 0;
  const report = () => { timer = first = 0; log("__SDOC_TOKEN__"); };
  const watch = root => new MutationObserver(() => {
    state.last = now();
    state.changes++;
    // Debounce, but still report about once a second during constant change.
    first ||= state.last;
    clearTimeout(timer);
    timer = setTimeout(report, state.last - first > 1000 ? 0 : 150);
  }).observe(root, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ["hidden", "open", "aria-expanded", "aria-selected"] });
  watch(document);
  const attach = Element.prototype.attachShadow;
  Element.prototype.attachShadow = function (init) {
    const root = attach.call(this, init);
    try { watch(root); } catch {}
    return root;
  };
})();
