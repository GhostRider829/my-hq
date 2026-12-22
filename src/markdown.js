// Small, safe markdown renderer for Claude's replies. Escapes ALL html first,
// then adds a fixed set of tags. Links open via the shell, never in the webview.
(function () {
  function esc(s) {
    return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
  }
  // Local file paths in replies: Windows drive paths or absolute paths. In the Tauri window the
  // asset protocol serves them; on the phone (no __TAURI__) the gateway's /file route does,
  // and that route only ever serves images under the home folder.
  // Never //host or /\host: Windows reads those as another computer and logs in to it.
  const LOCAL = /^(?:[A-Za-z]:[\\/]|\/(?![\/\\?]))/;
  const IMG_EXT = /\.(png|jpe?g|gif|webp|bmp|svg)$/i;
  function unesc(s) { return String(s).replace(/&quot;/g, '"').replace(/&gt;/g, ">").replace(/&lt;/g, "<").replace(/&amp;/g, "&"); }
  function cleanTarget(t) { t = String(t).trim(); return /^&lt;.*&gt;$/.test(t) ? t.slice(4, -4) : t; }
  function fileSrc(path) {
    const T = window.__TAURI__;
    if (T && T.core && T.core.convertFileSrc) return T.core.convertFileSrc(path);
    return "/file?p=" + encodeURIComponent(path);
  }
  // Returns an attribute-safe src: web targets are already escaped, local ones are URL-encoded.
  function imgSrc(target) {
    if (LOCAL.test(target) && IMG_EXT.test(target)) return fileSrc(unesc(target));
    return null;
  }
  // A picture from the web loads when you ask for it: loading one tells its server you looked,
  // and the address itself can carry text out of the chat.
  const loaded = new Set();
  function webImg(url, alt) {
    let host;
    try { const u = new URL(url); if (u.protocol !== "https:") return null; host = u.host; } catch (e) { return null; }
    if (loaded.has(url)) return '<img class="md-img" src="' + esc(url) + '" alt="' + alt + '" loading="lazy" referrerpolicy="no-referrer">';
    return '<button type="button" class="md-load" data-img="' + esc(url) + '" title="' + esc(url) + '">Load picture from ' + esc(host) + (alt ? ": " + alt : "") + "</button>";
  }
  function allowImg(url) { loaded.add(url); }
  function inline(s) {
    const codes = [], stash = [], hrefs = [];
    s = esc(s).replace(/`([^`]+)`/g, (_, c) => { codes.push(c); return "\u0000" + (codes.length - 1) + "\u0000"; });
    // Images and link targets are parked first so the emphasis rules cannot touch their paths.
    s = s.replace(/!\[([^\]]*)\]\(([^)\n]+)\)/g, (m, alt, t) => {
      t = cleanTarget(t);
      const src = imgSrc(t);
      const web = src ? null : webImg(unesc(t), alt);
      if (!src && !web) return m;
      stash.push(web || '<img class="md-img" src="' + src + '" alt="' + alt + '" loading="lazy">');
      return "\u0001" + (stash.length - 1) + "\u0001";
    });
    s = s.replace(/\[([^\]]+)\]\(([^)\n]+)\)/g, (m, text, t) => {
      t = cleanTarget(t);
      if (/^https?:\/\/[^\s]+$/.test(t)) hrefs.push('<a href="#" data-url="' + t + '" title="' + t + '">');
      else if (LOCAL.test(t)) hrefs.push('<a href="#" data-file="' + t + '" title="' + t + '">');
      else return m;
      return "[" + text + "]\u0002" + (hrefs.length - 1) + "\u0002";
    });
    s = s.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
    s = s.replace(/(^|[^*\w])\*([^*\s][^*]*?)\*(?!\w)/g, "$1<em>$2</em>");
    s = s.replace(/(^|[^\w])_([^_\s][^_]*?)_(?!\w)/g, "$1<em>$2</em>");
    s = s.replace(/~~([^~]+)~~/g, "<del>$1</del>");
    s = s.replace(/\[([^\]]+)\]\u0002(\d+)\u0002/g, (_, text, i) => hrefs[+i] + text + "</a>");
    s = s.replace(/\u0001(\d+)\u0001/g, (_, i) => stash[+i]);
    s = s.replace(/\u0000(\d+)\u0000/g, (_, i) => "<code>" + codes[+i] + "</code>");
    return s;
  }
  function list(lines, i) {
    const ordered = /^\s*\d+[.)]\s/.test(lines[i]);
    const re = ordered ? /^(\s*)\d+[.)]\s+(.*)$/ : /^(\s*)[-*+]\s+(.*)$/;
    let html = ordered ? "<ol>" : "<ul>";
    while (i < lines.length && re.test(lines[i])) {
      const m = re.exec(lines[i]);
      let item = inline(m[2]);
      i++;
      // Indented continuation lines and nested lists.
      const sub = [];
      while (i < lines.length && /^\s{2,}\S/.test(lines[i])) sub.push(lines[i++].replace(/^\s{2,4}/, ""));
      if (sub.length) item += render(sub.join("\n"));
      html += "<li>" + item + "</li>";
    }
    return [html + (ordered ? "</ol>" : "</ul>"), i];
  }
  function render(md) {
    const lines = String(md || "").replace(/\r/g, "").split("\n");
    let html = "", i = 0;
    while (i < lines.length) {
      const line = lines[i];
      if (/^\s*```/.test(line)) {
        const lang = line.trim().slice(3).trim();
        const buf = [];
        i++;
        while (i < lines.length && !/^\s*```/.test(lines[i])) buf.push(lines[i++]);
        i++;
        html += "<pre" + (lang ? ' data-lang="' + esc(lang) + '"' : "") + "><code>" + esc(buf.join("\n")) + "</code></pre>";
        continue;
      }
      const h = /^(#{1,6})\s+(.*)$/.exec(line);
      if (h) { const n = Math.min(h[1].length + 2, 6); html += "<h" + n + ">" + inline(h[2]) + "</h" + n + ">"; i++; continue; }
      if (/^\s*([-*_])\s*\1\s*\1[\s\1]*$/.test(line)) { html += "<hr>"; i++; continue; }
      if (/^\s*\|/.test(line) && i + 1 < lines.length && /^\s*\|?\s*:?-{2,}/.test(lines[i + 1])) {
        const row = (l) => l.trim().replace(/^\||\|$/g, "").split("|").map((c) => c.trim());
        const head = row(line);
        i += 2;
        let t = "<div class='tbl'><table><thead><tr>" + head.map((c) => "<th>" + inline(c) + "</th>").join("") + "</tr></thead><tbody>";
        while (i < lines.length && /^\s*\|/.test(lines[i])) {
          t += "<tr>" + row(lines[i]).map((c) => "<td>" + inline(c) + "</td>").join("") + "</tr>";
          i++;
        }
        html += t + "</tbody></table></div>";
        continue;
      }
      if (/^\s*>/.test(line)) {
        const buf = [];
        while (i < lines.length && /^\s*>/.test(lines[i])) buf.push(lines[i++].replace(/^\s*>\s?/, ""));
        html += "<blockquote>" + render(buf.join("\n")) + "</blockquote>";
        continue;
      }
      if (/^\s*([-*+]|\d+[.)])\s+/.test(line)) {
        const [l, next] = list(lines, i);
        html += l; i = next;
        continue;
      }
      if (!line.trim()) { i++; continue; }
      const buf = [];
      while (i < lines.length && lines[i].trim() && !/^\s*(```|#{1,6}\s|>|[-*+]\s|\d+[.)]\s|\|)/.test(lines[i])) buf.push(lines[i++]);
      if (!buf.length) buf.push(lines[i++]);
      html += "<p>" + buf.map(inline).join("<br>") + "</p>";
    }
    return html;
  }
  window.Markdown = { render, esc, webImg, allowImg };
})();
