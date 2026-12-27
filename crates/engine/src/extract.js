// Turns the live DOM into the JSON that `doc_model::Document` deserializes.
// Called as `(source)(options)`; returns a string.
(options => {
  "use strict";
  const { selector = null, raw = false } = options;
  const MAX_DEPTH = 24;       // keeps the JSON far below serde_json's recursion limit
  const MAX_BLOCKS = 40000;
  const CALLOUT = /(^|[\s_-])(admonition|callout|custom-block|notecard|markdown-alert|starlight-aside|alert)([\s_-]|$)/i;
  const CALLOUT_TITLE = ".admonition-title,.custom-block-title,.starlight-aside__title,.markdown-alert-title,.callout-title,[class*=admonitionHeading]";
  const KIND = /\b(note|tip|info|important|warning|caution|danger|success|error|failure|deprecated|experimental|example|bug|question|abstract|seealso|hint|attention)\b/i;
  // Permalink markers, copy buttons and text meant only for screen readers.
  const NOISE = ".headerlink,.header-anchor,.hash-link,.anchor-link,.heading-anchor,.sl-anchor-link,.doc-anchor,a.anchor,a.src,a.srclink,.viewcode-link," +
    ".visually-hidden,.sr-only,.screen-reader-text,.skip-link,#copy-path,.copy-icon,.clipboard-button,button.copy,.md-clipboard,.md-code__nav,.buttons>button," +
    // Language badges on code blocks, compatibility banners, rustdoc's toolbar and margin notes.
    ".example-header,[class*=language-]>.lang,.baseline-indicator,rustdoc-toolbar,.main-heading .sub-heading,.rightside,a.tooltip";
  const SITE_CHROME = "nav,footer,[role=navigation],[role=contentinfo],[role=banner],.theme-doc-footer,.pagination-nav,.prev-next,.md-source-file,.edit-link," +
    ".table-of-contents,.on-this-page,[id*=cookie i][class*=banner i],[class*=cookie-consent i],[id*=onetrust i]";
  const SKIP = new Set("SCRIPT STYLE NOSCRIPT TEMPLATE LINK META HEAD TITLE OBJECT EMBED AUDIO PARAM SOURCE TRACK DIALOG RP RT".split(" "));
  const INLINE_TAGS = new Set("A ABBR B BDI BDO CITE CODE DATA DEL DFN EM FONT I INS KBD LABEL MARK Q S SAMP SMALL SPAN STRIKE STRONG SUB SUP TIME TT U VAR WBR".split(" "));
  const PAGE_TOOL = /^((copy|copied|menu|view (as )?markdown|edit (this )?page|ask ai|open in|toggle)\b.*|expand|collapse|run|play)$/i;

  const elements = [];
  const register = el => elements.push(el) - 1;
  const clean = s => (s || "").replace(/\s+/g, " ").trim();
  const classes = el => typeof el.className === "string" ? el.className : el.getAttribute("class") || "";
  const matches = (el, sel) => { try { return el.matches(sel); } catch { return false; } };
  const children = node => {
    if (node.shadowRoot) return Array.from(node.shadowRoot.childNodes);
    if (node.localName === "slot") { const given = node.assignedNodes({ flatten: true }); if (given.length) return given; }
    return Array.from(node.childNodes);
  };
  const styles = new Map();
  const style = el => {
    let s = styles.get(el);
    if (!s) { const c = getComputedStyle(el); s = { display: c.display, row: /flex|grid/.test(c.display) && !c.flexDirection.startsWith("column") }; styles.set(el, s); }
    return s;
  };
  const HEADINGS = "h1,h2,h3,h4,h5,h6";
  const isNoise = el => {
    if (!matches(el, NOISE)) return false;
    // Some sites put the whole heading inside its permalink.
    const heading = el.closest(HEADINGS);
    return !heading || heading === el || clean(heading.textContent) !== clean(el.textContent);
  };
  let root;
  const skipped = el => {
    if (SKIP.has(el.nodeName)) return true;
    if (style(el).display === "none") return true;
    if (raw) return false;
    if (isNoise(el)) return true;
    return el !== root && matches(el, SITE_CHROME) && !selector;
  };
  const isInlineLevel = el => {
    const d = style(el).display;
    return d === "contents" ? INLINE_TAGS.has(el.nodeName) : d.startsWith("inline") || d.startsWith("ruby");
  };

  // ---- code -------------------------------------------------------------
  const KNOWN = /^(rust|javascript|js|jsx|typescript|ts|tsx|python|bash|shell|sh|console|html|css|json|toml|yaml|c|cpp|java|go|ruby|sql|diff|xml|php|swift|kotlin|lua|zig|vue|svelte)$/i;
  function language(pre) {
    const inner = pre.querySelector("code");
    let el = inner || pre;
    for (let hops = 0; el && hops < 6; hops++, el = el.parentElement) {
      const attr = el.getAttribute("data-lang") || el.getAttribute("data-language");
      if (attr) return attr.toLowerCase();
      const cls = classes(el);
      const named = /(?:^|\s)(?:language|lang|highlight-source|highlight|sourceCode)-([\w+#.-]+)/i.exec(cls) || /brush:\s*([\w+#-]+)/i.exec(cls);
      if (named && !/^(text|default|none|wrapper|plaintext|copy.*)$/i.test(named[1])) return named[1].toLowerCase();
      if (el === inner || el === pre) {
        const bare = cls.split(/\s+/).find(c => KNOWN.test(c));
        if (bare) return bare.toLowerCase();
      }
      if (el !== inner && el !== pre && el.querySelectorAll("pre").length > 1) break;
    }
    return "";
  }
  const CODE_NOISE = "button,.copy,.copy-button,.lineno,.linenos,.line-number,.line-numbers,.line-numbers-rows,.ln,.gutter,.boring,.src-line-numbers,[data-nosnippet]";
  function codeText(pre) {
    let out = "", added = false; // whether the last newline was ours, not the page's
    const walk = node => {
      for (const child of children(node)) {
        if (child.nodeType === 3) {
          // Lines that are blocks may also be separated by newline text: count it once.
          out += added && child.data.startsWith("\n") ? child.data.slice(1) : child.data;
          if (child.data) added = false;
          continue;
        }
        if (child.nodeType !== 1 || SKIP.has(child.nodeName)) continue;
        if (child.nodeName === "BR") { out += "\n"; added = false; continue; }
        if (matches(child, CODE_NOISE)) continue;
        const display = style(child).display;
        if (display === "none") continue;
        // Highlighters often make each line a block element with no newline text.
        const block = !display.startsWith("inline") && display !== "contents";
        if (block && out && !out.endsWith("\n")) out += "\n";
        const before = out.length;
        walk(child);
        if (block && (out.length === before || !out.endsWith("\n"))) { out += "\n"; added = true; }
      }
    };
    walk(pre);
    return out.replace(/\u00a0/g, " ").replace(/^(?:[ \t]*\n)+/, "").replace(/\s+$/, "");
  }

  // ---- pictures and controls --------------------------------------------
  function image(el) {
    const tag = el.localName, box = el.getBoundingClientRect();
    if (tag === "img") {
      const alt = clean(el.alt);
      if (box.width <= 2 || box.height <= 2) return alt ? { alt, src: el.currentSrc || el.src } : null;
      if (!alt && box.width <= 32 && box.height <= 32) return null;
      return { alt, src: el.currentSrc || el.src, width: box.width, height: box.height, el: register(el) };
    }
    // Small vector graphics are icons.
    if (box.width < 48 || box.height < 48) return null;
    const label = el.getAttribute("aria-label") || (tag === "svg" && el.querySelector("title")?.textContent) || (tag === "canvas" ? "canvas" : "diagram");
    return { alt: clean(label), src: "", width: box.width, height: box.height, el: register(el) };
  }
  const isTab = el => el.getAttribute("role") === "tab" || el.nodeName === "LABEL" && el.control?.type === "radio";
  function tab(el) {
    const on = el.control ? el.control.checked : el.getAttribute("aria-selected") === "true";
    const label = clean(el.textContent);
    return label ? { type: "control", kind: "tab", label, value: on ? "on" : "", el: register(el) } : null;
  }
  const labelOf = el => clean(el.getAttribute("aria-label") || el.labels?.[0]?.textContent || el.placeholder || el.title || el.name);
  function control(el) {
    if (el.disabled) return null;
    const tag = el.localName, type = (el.type || "").toLowerCase();
    if (tag === "select") {
      return { kind: "select", label: labelOf(el), value: clean(el.selectedOptions?.[0]?.textContent), el: register(el) };
    }
    if (tag === "textarea") return { kind: "input", label: labelOf(el), value: el.value, el: register(el) };
    if (tag === "input") {
      if (type === "hidden" || type === "radio" && el.labels?.length) return null;
      if (type === "checkbox" || type === "radio") return { kind: "checkbox", label: labelOf(el), value: el.checked ? "on" : "", el: register(el) };
      if (type === "submit" || type === "button" || type === "reset") return el.value ? { kind: "button", label: el.value, el: register(el) } : null;
      const search = type === "search" || el.getAttribute("role") === "searchbox";
      return { kind: search ? "search" : "input", label: labelOf(el), value: type === "password" ? "" : el.value, el: register(el) };
    }
    const label = clean(el.textContent) || clean(el.getAttribute("aria-label"));
    if (!label || PAGE_TOOL.test(label) && !raw) return null;
    return { kind: "button", label, el: register(el) };
  }

  // ---- inline content ---------------------------------------------------
  function pushText(out, text, marks) {
    text = text.replace(/[ \t\n\r\f]+/g, " ");
    if (!text) return;
    const last = out[out.length - 1];
    if (last?.type === "text" && !!last.bold === !!marks.bold && !!last.italic === !!marks.italic && !!last.strike === !!marks.strike) {
      last.text += text;
    } else {
      out.push({ type: "text", text, ...marks });
    }
  }
  const lastIsBreak = out => !out.length || out[out.length - 1].type === "break";
  function inlineChildren(el, out, marks, depth) {
    const row = style(el).row;
    for (const child of children(el)) {
      if (row) pushText(out, " ", marks);
      inline(child, out, marks, depth, row);
    }
  }
  function inline(node, out, marks, depth, inRow = false) {
    if (node.nodeType === 3) return pushText(out, node.data, marks);
    if (node.nodeType !== 1 || skipped(node)) return;
    if (depth > MAX_DEPTH) return pushText(out, node.textContent, marks);
    const go = m => inlineChildren(node, out, m, depth + 1);
    if (isTab(node)) {
      const found = tab(node);
      if (found) out.push(found, { type: "text", text: " " });
      return;
    }
    switch (node.nodeName) {
      case "BR": out.push({ type: "break" }); return;
      case "WBR": return;
      case "CODE": case "SAMP": case "TT": case "PRE": {
        const link = node.querySelector("a[href]");
        // Signatures link their types: keep the links, drop the code styling.
        if (link && node.nodeName !== "PRE") return go(marks);
        const text = node.nodeName === "PRE" ? codeText(node) : clean(node.textContent);
        if (text) out.push({ type: "code", text });
        return;
      }
      case "KBD": {
        if (node.querySelector("kbd")) return go(marks);
        const text = clean(node.textContent);
        if (text) out.push({ type: "key", text });
        return;
      }
      case "A": {
        const href = typeof node.href === "string" ? node.href : "";
        if (!href) return go(marks);
        const content = [];
        inlineChildren(node, content, marks, depth + 1);
        if (content.some(c => c.type !== "text" || c.text.trim())) out.push({ type: "link", href, el: register(node), content });
        else if (clean(node.getAttribute("aria-label")) && raw) out.push({ type: "link", href, el: register(node), content: [{ type: "text", text: clean(node.getAttribute("aria-label")) }] });
        return;
      }
      case "IMG": case "CANVAS": case "svg": {
        const found = image(node);
        if (found) out.push({ type: "image", ...found });
        return;
      }
      case "INPUT": case "SELECT": case "TEXTAREA": case "BUTTON": {
        const found = control(node);
        if (found) out.push({ type: "control", ...found });
        return;
      }
      case "MATH": case "math": {
        const tex = node.querySelector("annotation[encoding='application/x-tex']")?.textContent || node.getAttribute("alttext");
        if (tex) out.push({ type: "code", text: clean(tex) });
        else pushText(out, node.textContent, marks);
        return;
      }
      case "B": case "STRONG": return go({ ...marks, bold: true });
      case "I": case "EM": case "CITE": case "VAR": case "DFN": return go({ ...marks, italic: true });
      case "S": case "DEL": case "STRIKE": return go({ ...marks, strike: true });
      case "Q": pushText(out, "\u201c", marks); go(marks); pushText(out, "\u201d", marks); return;
      case "SUP": {
        const text = clean(node.textContent);
        if (/^\d+$/.test(text) && !node.querySelector("a")) return pushText(out, "^" + text, marks);
        return go(marks);
      }
    }
    if (matches(node, ".katex")) {
      const tex = node.querySelector("annotation[encoding='application/x-tex']")?.textContent;
      if (tex) { out.push({ type: "code", text: clean(tex) }); return; }
    }
    if (inRow || isInlineLevel(node)) return go(marks);
    // A block inside inline context (list text in a table cell, say) gets its own line.
    if (!lastIsBreak(out)) out.push({ type: "break" });
    go(marks);
    if (!lastIsBreak(out)) out.push({ type: "break" });
  }
  function trimInlines(list) {
    while (list.length && (list[0].type === "break" || list[0].type === "text" && !list[0].text.trim())) list.shift();
    while (list.length && (list[list.length - 1].type === "break" || list[list.length - 1].type === "text" && !list[list.length - 1].text.trim())) list.pop();
    if (list[0]?.type === "text") list[0].text = list[0].text.trimStart();
    const last = list[list.length - 1];
    if (last?.type === "text") last.text = last.text.trimEnd();
    return list;
  }
  const inlines = el => { const out = []; inlineChildren(el, out, {}, 0); return trimInlines(out); };

  // ---- blocks -----------------------------------------------------------
  let blockCount = 0;
  const headingId = el => el.id || el.querySelector("[id]")?.id || el.querySelector("a[name]")?.name ||
    (el.closest("section[id],div[id]")?.querySelector("h1,h2,h3,h4,h5,h6") === el ? el.closest("section[id],div[id]").id : "");

  function blocksOf(el, depth) {
    const out = [];
    let run = [];
    const flush = () => {
      const content = trimInlines(run);
      run = [];
      if (!content.length) return;
      if (content.length === 1 && content[0].type === "image") out.push(content[0]);
      else out.push({ type: "paragraph", content });
    };
    const visit = (node, inRow) => {
      if (blockCount > MAX_BLOCKS) return;
      if (node.nodeType === 3) return pushText(run, node.data, {});
      if (node.nodeType !== 1 || skipped(node)) return;
      const made = block(node, depth);
      if (made) { flush(); blockCount += made.length; out.push(...made); return; }
      if (/^(IMG|CANVAS|svg)$/.test(node.nodeName)) {
        const found = image(node);
        if (!found) return;
        // Badges flow with text; pictures stand alone.
        if ((found.height || 0) >= 64) { flush(); out.push({ type: "image", ...found }); } else run.push({ type: "image", ...found });
        return;
      }
      // Items laid out side by side with no structure of their own read as one line.
      const flows = (inRow || isTab(node)) && !holdsBlocks(node);
      if (flows || node.nodeName === "BR" || /^(INPUT|SELECT|TEXTAREA|BUTTON)$/.test(node.nodeName) || isInlineLevel(node) && !holdsBlocks(node) || depth > MAX_DEPTH) {
        if (inRow) pushText(run, " ", {});
        return inline(node, run, {}, 0, inRow);
      }
      const inner = isInlineLevel(node);
      if (!inner) flush();
      for (const child of children(node)) visit(child, style(node).row);
      if (!inner) flush();
    };
    for (const child of children(el)) visit(child, style(el).row);
    flush();
    return out;
  }
  const BLOCKS = "p,pre,ul,ol,dl,table,blockquote,details,h1,h2,h3,h4,h5,h6,hr,figure,div,section,article,iframe";
  const holdsBlocks = el => el.nodeName !== "A" && el.nodeName !== "BUTTON" && !!(el.shadowRoot || el.querySelector(BLOCKS));

  /** Blocks for elements with their own meaning, or null to flow through. */
  function block(el, depth) {
    if (depth > MAX_DEPTH) return null;
    const next = depth + 1, name = el.nodeName, cls = classes(el);
    if (/^H[1-6]$/.test(name) || el.getAttribute("role") === "heading") {
      const content = inlines(el);
      return content.length ? [{ type: "heading", level: +(name[1] > 0 ? name[1] : el.getAttribute("aria-level") || 2), id: headingId(el), content }] : [];
    }
    if (el.getAttribute("role") === "tablist") {
      const content = trimInlines(Array.from(el.querySelectorAll("[role=tab]")).flatMap(t => { const c = tab(t); return c ? [c, { type: "text", text: " " }] : []; }));
      return content.length ? [{ type: "paragraph", content }] : [];
    }
    if (name === "DETAILS") {
      const summary = Array.from(el.children).find(c => c.nodeName === "SUMMARY");
      const heading = summary?.querySelector("h1,h2,h3,h4,h5,h6");
      const body = [];
      const rest = document.createDocumentFragment ? Array.from(el.childNodes).filter(c => c !== summary) : [];
      for (const child of rest) if (child.nodeType === 1 && !skipped(child)) body.push(...(block(child, next) || blocksOf(child, next)));
        else if (child.nodeType === 3 && child.data.trim()) body.push({ type: "paragraph", content: [{ type: "text", text: clean(child.data) }] });
      // rustdoc wraps every method in an open <details>: read those as sections.
      if (heading && el.open) return [...(block(heading, next) || []), ...body];
      const label = summary ? inlines(summary) : [];
      if (!label.length && el.open) return body;
      return [{ type: "details", summary: label, open: el.open, el: summary ? register(summary) : null, blocks: body }];
    }
    // Not the parts of a callout, such as `starlight-aside__content`.
    const isCallout = cls.split(/\s+/).some(c => CALLOUT.test(c) && !/__|title|heading|content|body|icon|inner/i.test(c));
    if (isCallout && !INLINE_TAGS.has(name) && !raw) {
      const heading = el.querySelector(CALLOUT_TITLE);
      const kind = (KIND.exec(cls) || KIND.exec(el.getAttribute("data-type") || "") || ["note"])[0].toLowerCase();
      let title = heading ? clean(heading.textContent) : "";
      if (title.toLowerCase() === kind) title = "";
      if (heading) styles.set(heading, { display: "none" });
      const inner = blocksOf(el, next);
      if (heading) styles.delete(heading);
      // "Note: ..." under a NOTE label says it twice.
      const lead = inner[0]?.type === "paragraph" && inner[0].content[0];
      if (!title && lead?.bold && lead.text.trim().replace(/:$/, "").toLowerCase() === kind) {
        inner[0].content.shift();
        trimInlines(inner[0].content);
      }
      return inner.length || title ? [{ type: "callout", kind, title, blocks: inner }] : [];
    }
    switch (name) {
      case "PRE": {
        const text = codeText(el);
        return text.trim() ? [{ type: "code", lang: language(el), text }] : [];
      }
      case "BLOCKQUOTE": { const inner = blocksOf(el, next); return inner.length ? [{ type: "quote", blocks: inner }] : []; }
      case "HR": return [{ type: "rule" }];
      case "UL": case "OL": case "MENU": {
        const items = [];
        for (const child of children(el)) {
          if (child.nodeType !== 1 || skipped(child)) continue;
          const box = child.querySelector(":scope > input[type=checkbox], :scope > label > input[type=checkbox], :scope > p > input[type=checkbox]");
          if (box) styles.set(box, { display: "none" });
          const inner = blocksOf(child, next);
          if (inner.length) items.push(box ? { checked: box.checked, blocks: inner } : { blocks: inner });
        }
        return items.length ? [{ type: "list", ordered: name === "OL", start: name === "OL" ? el.start || 1 : 1, items }] : [];
      }
      case "DL": {
        const items = [];
        const rows = Array.from(el.children).flatMap(c => c.nodeName === "DIV" ? Array.from(c.children) : [c]);
        for (const row of rows) {
          if (skipped(row)) continue;
          if (row.nodeName === "DT") items.push({ id: row.id || row.querySelector("[id]")?.id || "", term: inlines(row), blocks: [] });
          else if (row.nodeName === "DD") {
            if (!items.length) items.push({ term: [], blocks: [] });
            items[items.length - 1].blocks.push(...blocksOf(row, next));
          }
        }
        return items.length ? [{ type: "definitions", items }] : [];
      }
      case "TABLE": return table(el, next);
      case "IFRAME": case "VIDEO": {
        const src = el.src || el.currentSrc;
        if (!src || !/^https?:/.test(src)) return [];
        const label = clean(el.title) || (name === "VIDEO" ? "video" : "embedded page");
        return [{ type: "paragraph", content: [{ type: "link", href: src, content: [{ type: "text", text: label }] }] }];
      }
    }
    return null;
  }
  function table(el, depth) {
    const code = el.querySelector("td.code pre, td.rouge-code pre, .linenos ~ td pre, .linenos ~ .code pre");
    if (code) return block(code, depth);
    if (el.getAttribute("role") === "presentation" || el.querySelector("table,pre")) {
      return Array.from(el.rows).flatMap(r => Array.from(r.cells)).flatMap(c => skipped(c) ? [] : blocksOf(c, depth));
    }
    const out = [];
    const caption = el.caption && clean(el.caption.textContent);
    if (caption) out.push({ type: "paragraph", content: [{ type: "text", text: caption, italic: true }] });
    let header = [];
    const rows = [], spans = [];
    for (const tr of el.rows) {
      if (skipped(tr)) continue;
      const row = [];
      const fill = () => { while (spans[row.length] > 0) { spans[row.length]--; row.push({ content: [] }); } };
      let allHeadings = tr.cells.length > 0;
      for (const cell of tr.cells) {
        if (skipped(cell)) continue;
        fill();
        allHeadings &&= cell.nodeName === "TH";
        const align = getComputedStyle(cell).textAlign;
        const at = row.length;
        row.push({ content: inlines(cell), align: /right|end/.test(align) ? "right" : /center/.test(align) && cell.nodeName !== "TH" ? "center" : "left" });
        for (let i = 1; i < Math.min(cell.colSpan, 50); i++) row.push({ content: [] });
        if (cell.rowSpan > 1) for (let i = at; i < row.length; i++) spans[i] = Math.min(cell.rowSpan, 1000) - 1;
      }
      fill();
      if (!row.some(c => c.content.length)) continue;
      if (!header.length && !rows.length && (allHeadings || tr.parentElement.nodeName === "THEAD")) header = row; else rows.push(row);
    }
    if (rows.length || header.length) out.push({ type: "table", header, rows });
    return out;
  }

  // ---- finding the article, sidebar and search box ----------------------
  const CONTENT = ["#main-content", ".theme-doc-markdown", ".vp-doc", ".md-content__inner", ".sl-markdown-content", "[itemprop=articleBody]",
    "div.body[role=main]", "main article", "main", "[role=main]", "article", "#content"];
  function findRoot() {
    if (raw) return document.body;
    for (const sel of CONTENT) {
      const found = Array.from(document.querySelectorAll(sel)).filter(e => style(e).display !== "none" && e.textContent.trim());
      if (found.length === 1) return found[0];
      // Several articles are a feed: take what holds them all.
      if (found.length > 1 && !sel.includes("article")) return found[0];
    }
    return document.body;
  }
  function findNav() {
    const SIDEBAR = [".sidebar-elems", "#mdbook-sidebar", "nav.sidebar", "#sidebar", ".theme-doc-sidebar-menu", ".VPSidebar", ".md-sidebar--primary", ".wy-menu", ".sphinxsidebar",
      ".sidebar-tree", "#starlight__sidebar", ".left-sidebar", ".sidebar", "aside nav", "aside", "nav", "[role=navigation]"];
    for (const sel of SIDEBAR) {
      const best = Array.from(document.querySelectorAll(sel)).filter(e => !e.contains(root) && !root.contains(e) || matches(e, ".sidebar-elems"))
        .map(e => [e, e.querySelectorAll("a[href]").length]).sort((a, b) => b[1] - a[1])[0];
      if (best && best[1] >= 3) return best[0];
    }
    return null;
  }
  function navLinks(nav) {
    const seen = new Set(), links = [];
    for (const a of nav.querySelectorAll("a[href]")) {
      const text = clean(a.textContent);
      if (!text || typeof a.href !== "string" || !/^(https?|file):/.test(a.href) || seen.has(a.href + text)) continue;
      seen.add(a.href + text);
      let depth = 0;
      for (let p = a.parentElement; p && p !== nav; p = p.parentElement) if (/^(UL|OL)$/.test(p.nodeName)) depth++;
      links.push({ text, href: a.href, depth: Math.max(0, Math.min(depth - 1, 8)), current: a.getAttribute("aria-current") === "page" || a.href === location.href });
      if (links.length >= 2000) break;
    }
    return links;
  }
  const SEARCH = "input[type=search],input[role=searchbox],[role=search] input:not([type=hidden]),input.search-input,#searchbar,#rtd-search-form input,input[name=q],input[name=search]";
  const SEARCH_BUTTON = ".DocSearch-Button,button[aria-label*=search i],button[class*=search i],[data-open-modal],#search-toggle,#mdbook-search-toggle,a.search-button";
  const search = document.querySelector(SEARCH) || document.querySelector(SEARCH_BUTTON);

  let blocks = [];
  if (selector) {
    for (const el of document.querySelectorAll(selector)) { root = el; blocks.push(...(block(el, 0) || blocksOf(el, 0))); }
  } else if (document.body) {
    root = findRoot();
    blocks = blocksOf(root, 0);
    // Breadcrumbs and page tools above the title.
    const top = blocks.findIndex(b => b.type === "heading" && b.level === 1);
    if (!raw && top > 0 && blocks.slice(0, top).every(b => /^(paragraph|list|control)$/.test(b.type)) && JSON.stringify(blocks.slice(0, top)).length < 3000) blocks.splice(0, top);
    if (!raw && !blocks.some(b => b.type === "heading" && b.level === 1)) {
      // Some themes put the page title outside the article.
      const h1 = Array.from(document.querySelectorAll("h1")).find(h => !root.contains(h) && !h.closest("header.VPNav,nav,footer") && !matches(h, ".menu-title") && style(h).display !== "none");
      if (h1) blocks.unshift(...block(h1, 0));
    }
  }
  const nav = selector || !document.body ? null : findNav();
  // Servo's built-in failure pages (components/default-resources: neterror, badcert).
  let error = "";
  const first = document.body?.querySelector("p")?.textContent || "";
  if (document.title === "Error loading page" && first.startsWith("Could not load the requested page:")) error = clean(first.slice(35)) || "unknown error";
  else if (document.title === "Certificate error" && document.getElementById("allow")) error = "Certificate error: " + clean(first);
  const result = { error, title: clean(document.title), url: location.href, blocks, nav: nav ? navLinks(nav) : [], search: search ? register(search) : null };
  // Later clicks and measurements refer to elements by index into this list.
  Object.defineProperty(window, "__sdocElements", { value: elements, configurable: true });
  return JSON.stringify(result);
})
