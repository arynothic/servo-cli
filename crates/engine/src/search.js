// Drives the page's own search. Called repeatedly as `(source)(query, tick)` until it
// reports results; returns JSON: { state: "wait" | "results" | "submitted" | "missing", results }.
((query, tick) => {
  const visible = el => { const r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(el).visibility !== "hidden"; };
  const clean = s => (s || "").replace(/\s+/g, " ").trim();
  /** Text split where block elements start and end: title, breadcrumb, summary. */
  const parts = (el, out = [""]) => {
    for (const node of el.childNodes) {
      if (node.nodeType === 3) out[out.length - 1] += node.data;
      if (node.nodeType !== 1 || /^(SVG|SCRIPT|STYLE)$/i.test(node.nodeName)) continue;
      const block = !/^(inline|contents|none)/.test(getComputedStyle(node).display);
      if (block) out.push("");
      parts(node, out);
      if (block) out.push("");
    }
    return out;
  };
  const reply = (state, results = []) => JSON.stringify({ state, results });
  const INPUTS = ".DocSearch-Input,.VPLocalSearchBox input,.pagefind-ui__search-input,input.md-search__input,input.search-input,#mdbook-searchbar,#searchbar,input[type=search],input[role=searchbox],input[role=combobox],[role=search] input:not([type=hidden]),#rtd-search-form input,input[name=q],input[name=search]";
  const BUTTONS = ".DocSearch-Button,#search-toggle,#mdbook-search-toggle,#search-button a,#search-button,[data-open-modal],label[for=__search],button[aria-label*=search i],button[class*=search i],a.search-button,mdn-search-button button";
  const RESULTS = ".DocSearch-Hits a[href],.VPLocalSearchBox .results a[href],.pagefind-ui__results a[href],.md-search-result__list a[href],#mdbook-searchresults a[href],#searchresults a[href],#search .search-results a[href],.search-results a[href],[role=listbox] a[href],[role=option] a[href],ul.search a[href]";
  const roots = [document];
  for (const host of document.querySelectorAll("*")) if (host.shadowRoot) roots.push(host.shadowRoot);
  const all = sel => roots.flatMap(r => Array.from(r.querySelectorAll(sel)));
  const store = window.__sdocSearch ||= {};
  const input = all(INPUTS).find(visible);
  if (!input) {
    const button = all(BUTTONS).find(visible) || all(BUTTONS)[0];
    if (!button && tick > 3) return reply("missing");
    if (button && store.opened !== query) { store.opened = query; button.click(); }
    return reply(tick > 20 ? "missing" : "wait");
  }
  if (store.query !== query) {
    store.query = query;
    input.focus();
    const proto = input instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, "value").set.call(input, query);
    const key = { key: query.slice(-1), bubbles: true, composed: true };
    input.dispatchEvent(new KeyboardEvent("keydown", key));
    input.dispatchEvent(new InputEvent("input", { bubbles: true, composed: true, data: query, inputType: "insertText" }));
    input.dispatchEvent(new KeyboardEvent("keyup", key));
    input.dispatchEvent(new Event("change", { bubbles: true }));
    return reply("wait");
  }
  const seen = new Set(), results = [];
  for (const a of all(RESULTS)) {
    const text = parts(a).map(clean).filter(Boolean).join(" - ");
    if (!text || !a.href || seen.has(a.href)) continue;
    seen.add(a.href);
    results.push({ text: text.slice(0, 200), href: a.href });
    if (results.length >= 100) break;
  }
  if (results.length) return reply("results", results);
  if (tick === 14 && input.form) { store.query = store.opened = null; input.form.requestSubmit(); return reply("submitted"); }
  return reply("wait");
})
