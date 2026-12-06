function fetchJson(url) {
  const res = host.http.fetch({ url, method: "GET" });
  if (res.status < 200 || res.status >= 300) {
    throw new Error("Codeforces HTTP " + res.status + " for " + url);
  }
  const data = JSON.parse(res.body);
  if (data.status !== "OK") {
    throw new Error("Codeforces API error: " + (data.comment || "unknown"));
  }
  return data.result;
}

function mapVerdict(verdict) {
  switch (verdict) {
    case "OK":
      return "AC";
    case "WRONG_ANSWER":
      return "WA";
    case "TIME_LIMIT_EXCEEDED":
      return "TLE";
    case "MEMORY_LIMIT_EXCEEDED":
      return "MLE";
    case "RUNTIME_ERROR":
      return "RE";
    case "COMPILATION_ERROR":
      return "CE";
    case "PRESENTATION_ERROR":
      return "PE";
    default:
      return "OTHER";
  }
}

function verify(ctx) {
  const handle = String((ctx && ctx.handle) || "").trim();
  if (!handle) {
    return { ok: false, message: "handle is required" };
  }
  try {
    const users = fetchJson(
      "https://codeforces.com/api/user.info?handles=" + encodeURIComponent(handle)
    );
    if (!Array.isArray(users) || users.length === 0) {
      return { ok: false, message: "User not found" };
    }
    return { ok: true, handle: users[0].handle };
  } catch (e) {
    return { ok: false, message: String(e && e.message ? e.message : e) };
  }
}

function syncAccount(ctx) {
  const handle = String((ctx && ctx.handle) || "").trim();
  const users = fetchJson(
    "https://codeforces.com/api/user.info?handles=" + encodeURIComponent(handle)
  );
  const user = users[0] || { handle };
  let ratingRows = [];
  try {
    ratingRows = fetchJson(
      "https://codeforces.com/api/user.rating?handle=" + encodeURIComponent(handle)
    );
  } catch (_) {
    ratingRows = [];
  }

  const rating_history = ratingRows.map((row) => ({
    contest_id: String(row.contestId),
    contest_name: String(row.contestName || ""),
    rating_before: Number(row.oldRating || 0),
    rating_after: Number(row.newRating || 0),
    rank: row.rank != null ? Number(row.rank) : null,
    at: Number(row.ratingUpdateTimeSeconds || 0),
  }));

  return {
    handle: user.handle || handle,
    rating: user.rating != null ? Number(user.rating) : null,
    max_rating: user.maxRating != null ? Number(user.maxRating) : null,
    rank: user.rank ? String(user.rank) : null,
    rating_history,
  };
}

const CF_PAGE_SIZE = 1000;
const CF_MAX_PAGES = 100;

function fetchPageWithRetry(url, pageIndex) {
  try {
    return fetchJson(url);
  } catch (firstErr) {
    try {
      return fetchJson(url);
    } catch (secondErr) {
      const detail = String(
        (secondErr && secondErr.message) ||
          (firstErr && firstErr.message) ||
          secondErr ||
          firstErr
      );
      if (pageIndex === 0) {
        throw new Error(detail);
      }
      throw new Error(
        "Codeforces pagination failed on page " + (pageIndex + 1) + ": " + detail
      );
    }
  }
}

function syncSubmissions(ctx, cursor) {
  const handle = String((ctx && ctx.handle) || "").trim();
  const lastSeenId = cursor != null && cursor !== "" ? Number(cursor) : 0;

  let maxId = lastSeenId;
  let minTestingId = null;
  const submissions = [];
  const seenIds = new Set();

  for (let page = 0; page < CF_MAX_PAGES; page++) {
    const from = page * CF_PAGE_SIZE + 1;
    const rows = fetchPageWithRetry(
      "https://codeforces.com/api/user.status?handle=" +
        encodeURIComponent(handle) +
        "&from=" +
        from +
        "&count=" +
        CF_PAGE_SIZE,
      page
    );
    if (!Array.isArray(rows) || rows.length === 0) {
      break;
    }

    let reachedCursor = false;
    for (const row of rows) {
      const id = Number(row.id);
      if (lastSeenId > 0 && id <= lastSeenId) {
        reachedCursor = true;
        continue;
      }
      if (seenIds.has(id)) {
        continue;
      }
      seenIds.add(id);
      if (row.verdict === "TESTING" || row.verdict == null) {
        if (minTestingId == null || id < minTestingId) {
          minTestingId = id;
        }
      } else if (id > maxId) {
        maxId = id;
      }
      const prob = row.problem || {};
      const cid = prob.contestId != null ? String(prob.contestId) : null;
      const idx = prob.index ? String(prob.index) : null;
      const problem_key = cid && idx ? cid + idx : String(prob.name || id);
      let problem_url = null;
      if (cid && idx) {
        const prefix = Number(cid) >= 100000 ? "gym" : "contest";
        problem_url = "https://codeforces.com/" + prefix + "/" + cid + "/problem/" + idx;
      }
      const raw_rating = prob.rating != null ? Number(prob.rating) : null;

      submissions.push({
        submission_id: String(id),
        handle,
        contest_id: cid,
        problem_index: idx,
        problem_key,
        problem_title: String(prob.name || problem_key),
        problem_url,
        raw_rating,
        tags: Array.isArray(prob.tags) ? prob.tags.map(String) : [],
        verdict: mapVerdict(row.verdict),
        language: row.programmingLanguage ? String(row.programmingLanguage) : null,
        submitted_at: Number(row.creationTimeSeconds || 0),
      });
    }

    if (reachedCursor || rows.length < CF_PAGE_SIZE) {
      break;
    }
  }

  // Never advance the cursor past any still-TESTING submission so its final verdict is picked up
  // on the next incremental sync.
  const safeMaxId =
    minTestingId != null
      ? Math.max(lastSeenId, Math.min(maxId, minTestingId - 1))
      : maxId;

  return {
    submissions,
    next_cursor: safeMaxId > 0 ? String(safeMaxId) : cursor || null,
  };
}

function fetchContests(_ctx) {
  const rows = fetchJson("https://codeforces.com/api/contest.list?gym=false");
  const contests = [];
  for (const row of rows) {
    if (row.phase !== "BEFORE" && row.phase !== "CODING") {
      continue;
    }
    contests.push({
      contest_id: String(row.id),
      name: String(row.name || ""),
      start_time: Number(row.startTimeSeconds || 0),
      duration_sec: Number(row.durationSeconds || 0),
      format: row.type ? String(row.type) : null,
      url: "https://codeforces.com/contest/" + row.id,
    });
  }
  contests.sort((a, b) => a.start_time - b.start_time);
  return contests;
}

function parseProblemUrl(rawUrl) {
  if (typeof rawUrl !== "string") {
    return null;
  }
  const trimmed = rawUrl.trim();
  const patterns = [
    /^https?:\/\/(?:www\.|m\.)?codeforces\.com\/problemset\/problem\/(\d+)\/([A-Za-z0-9]+)(?:[/?#].*)?$/i,
    /^https?:\/\/(?:www\.|m\.)?codeforces\.com\/contest\/(\d+)\/problem\/([A-Za-z0-9]+)(?:[/?#].*)?$/i,
    /^https?:\/\/(?:www\.|m\.)?codeforces\.com\/gym\/(\d+)\/problem\/([A-Za-z0-9]+)(?:[/?#].*)?$/i,
  ];
  for (const re of patterns) {
    const m = trimmed.match(re);
    if (m) {
      const contest_id = m[1];
      const problem_index = m[2].toUpperCase();
      return {
        platform: "codeforces",
        problem_id: contest_id + problem_index,
        contest_id,
        problem_index,
        url: trimmed,
      };
    }
  }
  return null;
}

function decodeHtmlEntities(str) {
  if (!str) return "";
  return String(str)
    .replace(/&nbsp;/gi, " ")
    .replace(/&lt;/gi, "<")
    .replace(/&gt;/gi, ">")
    .replace(/&quot;/gi, '"')
    .replace(/&#39;|&apos;/gi, "'")
    .replace(/&#x([0-9a-fA-F]+);/g, (_, hex) => {
      const code = parseInt(hex, 16);
      return Number.isFinite(code) ? String.fromCodePoint(code) : "";
    })
    .replace(/&#(\d+);/g, (_, dec) => {
      const code = parseInt(dec, 10);
      return Number.isFinite(code) ? String.fromCodePoint(code) : "";
    })
    .replace(/&amp;/gi, "&");
}

function resolveCfUrl(href) {
  const s = String(href || "").trim();
  if (!s) return "";
  if (/^https?:\/\//i.test(s)) return s;
  if (s.startsWith("//")) return "https:" + s;
  if (s.startsWith("/")) return "https://codeforces.com" + s;
  return "https://codeforces.com/" + s;
}

function convertCfMathDelimiters(text) {
  // Single-pass left-to-right scanner so adjacent inline math like
  // `$$$a_i := a_i \oplus a_{i+1}$$$$$$^{\text{*}}$$$` closes the first inline span
  // on the first 3 `$` and opens the next inline span on the remaining 3 `$`,
  // instead of misparsing the middle `$$$$$$` as a display-math delimiter.
  let out = "";
  let i = 0;
  const n = text.length;
  let mode = 0; // 0 = outside, 1 = inline ($$$), 2 = display ($$$$$$)
  let buf = "";

  while (i < n) {
    if (text[i] === "$") {
      let run = 0;
      while (i + run < n && text[i + run] === "$") run++;

      if (mode === 0) {
        if (run >= 6) {
          mode = 2;
          buf = "";
          i += 6;
          continue;
        }
        if (run >= 3) {
          mode = 1;
          buf = "";
          i += 3;
          continue;
        }
        out += text.slice(i, i + run);
        i += run;
        continue;
      }

      if (mode === 1) {
        if (run >= 3) {
          const tex = buf.trim().replace(/\s{2,}/g, " ");
          if (tex) {
            if (out.endsWith("$")) out += " ";
            out += "$" + tex + "$";
          }
          buf = "";
          mode = 0;
          i += 3;
          continue;
        }
        buf += text.slice(i, i + run);
        i += run;
        continue;
      }

      // mode === 2 (display)
      if (run >= 6) {
        const tex = buf.trim();
        out += tex ? "\n$$\n" + tex + "\n$$\n" : "";
        buf = "";
        mode = 0;
        i += 6;
        continue;
      }
      buf += text.slice(i, i + run);
      i += run;
      continue;
    }

    if (mode === 0) {
      out += text[i];
    } else {
      buf += text[i];
    }
    i++;
  }

  // Unclosed delimiter fallback: preserve original text verbatim.
  if (mode === 1) out += "$$$" + buf;
  else if (mode === 2) out += "$$$$$$" + buf;
  return out;
}

function cfHtmlToMd(html) {
  if (!html) return "";
  let s = String(html);
  s = s.replace(/<script[\s\S]*?<\/script>/gi, "");
  s = s.replace(/<style[\s\S]*?<\/style>/gi, "");
  s = s.replace(/<div[^>]*class="[^"]*section-title[^"]*"[^>]*>[\s\S]*?<\/div>/gi, "");

  // Protect <pre> blocks first
  const preBlocks = [];
  s = s.replace(/<pre[^>]*>([\s\S]*?)<\/pre>/gi, (_, inner) => {
    const text = decodeHtmlEntities(
      inner.replace(/<br\s*\/?>/gi, "\n").replace(/<\/div>/gi, "\n").replace(/<[^>]+>/g, "")
    ).replace(/\r\n/g, "\n");
    const token = "\u0000PRE" + preBlocks.length + "\u0000";
    preBlocks.push("\n```\n" + text.replace(/^\n+|\n+$/g, "") + "\n```\n");
    return token;
  });

  // Images & links
  s = s.replace(/<img[^>]*src=["']([^"']+)["'][^>]*>/gi, (_, src) => {
    return "![](" + resolveCfUrl(src) + ")";
  });
  s = s.replace(/<a[^>]*href=["']([^"']+)["'][^>]*>([\s\S]*?)<\/a>/gi, (_, href, text) => {
    const label = decodeHtmlEntities(text.replace(/<[^>]+>/g, "")).trim();
    const target = resolveCfUrl(href);
    return label ? "[" + label + "](" + target + ")" : target;
  });

  // Codeforces TeX font-style spans
  s = s.replace(/<span[^>]*class="[^"]*tex-font-style-tt[^"]*"[^>]*>([\s\S]*?)<\/span>/gi, (_, inner) => {
    const code = decodeHtmlEntities(inner.replace(/<[^>]+>/g, ""));
    return "`" + code + "`";
  });
  s = s.replace(/<span[^>]*class="[^"]*tex-font-style-bf[^"]*"[^>]*>([\s\S]*?)<\/span>/gi, (_, inner) => {
    return "**" + inner.trim() + "**";
  });
  s = s.replace(/<span[^>]*class="[^"]*tex-font-style-it[^"]*"[^>]*>([\s\S]*?)<\/span>/gi, (_, inner) => {
    return "*" + inner.trim() + "*";
  });

  // Standard inline tags
  s = s.replace(/<code[^>]*>([\s\S]*?)<\/code>/gi, (_, inner) => {
    const code = decodeHtmlEntities(inner.replace(/<[^>]+>/g, ""));
    return "`" + code + "`";
  });
  s = s.replace(/<(?:strong|b)[^>]*>([\s\S]*?)<\/(?:strong|b)>/gi, (_, inner) => {
    return "**" + inner.trim() + "**";
  });
  s = s.replace(/<(?:em|i)[^>]*>([\s\S]*?)<\/(?:em|i)>/gi, (_, inner) => {
    return "*" + inner.trim() + "*";
  });

  // Lists & block structure (keep list items tight)
  s = s.replace(/<li[^>]*>([\s\S]*?)<\/li>/gi, (_, inner) => {
    const item = inner
      .replace(/<\/?p[^>]*>/gi, "")
      .replace(/\s*\n+\s*/g, " ")
      .trim();
    return "\n- " + item;
  });
  s = s.replace(/<ul[^>]*>|<ol[^>]*>/gi, "\n");
  s = s.replace(/<\/(?:ul|ol)>/gi, "\n\n");
  s = s.replace(/<br\s*\/?>/gi, "\n");
  s = s.replace(/<\/(?:p|div|blockquote|h[1-6])>/gi, "\n\n");
  s = s.replace(/<[^>]+>/g, "");
  s = decodeHtmlEntities(s);

  // Convert Codeforces MathJax delimiters with a left-to-right scanner
  s = convertCfMathDelimiters(s);

  for (let i = 0; i < preBlocks.length; i++) {
    s = s.replace("\u0000PRE" + i + "\u0000", preBlocks[i]);
  }

  return s
    .replace(/\r\n/g, "\n")
    .replace(/[ \t]+\n/g, "\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

function extractCfSamplePre(preHtml) {
  if (!preHtml) return "";
  let s = String(preHtml);
  // New Codeforces wraps each line inside `<div class="test-example-line ...">...</div>`.
  if (/test-example-line/i.test(s)) {
    const lines = [];
    const re = /<div[^>]*class="[^"]*test-example-line[^"]*"[^>]*>([\s\S]*?)<\/div>/gi;
    let m;
    while ((m = re.exec(s)) !== null) {
      const line = decodeHtmlEntities(m[1].replace(/<br\s*\/?>/gi, "\n").replace(/<[^>]+>/g, ""));
      lines.push(line);
    }
    if (lines.length > 0) {
      return lines.join("\n").replace(/\r\n/g, "\n");
    }
  }
  s = s.replace(/<br\s*\/?>/gi, "\n").replace(/<\/div>/gi, "\n").replace(/<[^>]+>/g, "");
  return decodeHtmlEntities(s).replace(/\r\n/g, "\n").replace(/^\n+|\n+$/g, "");
}

function fetchProblem(_ctx, problemId) {
  const pid = String(problemId || "").trim().toUpperCase();
  const m = pid.match(/^(\d+)([A-Z][A-Z0-9]*)$/);
  if (!m) {
    return null;
  }
  const contestId = m[1];
  const index = m[2];
  const contestNum = Number(contestId);
  const url =
    contestNum >= 100000
      ? "https://codeforces.com/gym/" + contestId + "/problem/" + index
      : "https://codeforces.com/problemset/problem/" + contestId + "/" + index;

  let res;
  try {
    res = host.http.fetch({
      url,
      method: "GET",
      headers: {
        "User-Agent": "XCPC-Workstation/0.8",
        Accept: "text/html,application/xhtml+xml",
      },
    });
  } catch (_) {
    return null;
  }

  // Graceful degradation on Cloudflare 403 / non-200: return null so cached metadata is kept.
  if (!res || res.status < 200 || res.status >= 300 || !res.body) {
    return null;
  }
  const html = String(res.body);
  const stmtNodes = host.html.select(html, ".problem-statement");
  if (stmtNodes.length === 0) {
    return null;
  }
  const stmtHtml = stmtNodes[0].html;

  // Title
  let title = pid;
  const titleNodes = host.html.select(stmtHtml, ".header .title");
  if (titleNodes.length > 0) {
    const raw = decodeHtmlEntities(titleNodes[0].text || "")
      .replace(/^[A-Za-z0-9]+\.\s*/, "")
      .trim();
    if (raw) title = raw;
  }

  // Tags & rating from sidebar `.tag-box`
  const tags = [];
  let raw_rating = null;
  const tagNodes = host.html.select(html, ".tag-box");
  for (const tn of tagNodes) {
    const text = decodeHtmlEntities(tn.text || "").trim();
    if (!text) continue;
    const rm = text.match(/^\*(\d+)$/);
    if (rm) {
      raw_rating = Number(rm[1]);
    } else if (!tags.includes(text)) {
      tags.push(text);
    }
  }

  // Statement sections
  const mdParts = [];
  // Direct child divs of `.problem-statement`: the legend/body is the first unnamed div after `.header`.
  const directDivs = host.html.select(html, ".problem-statement > div");
  for (const d of directDivs) {
    const cls = String((d.attrs && d.attrs.class) || "");
    if (
      /\b(?:header|input-specification|output-specification|interaction|sample-tests|note)\b/.test(
        cls
      )
    ) {
      continue;
    }
    const bodyMd = cfHtmlToMd(d.html);
    if (bodyMd) {
      mdParts.push(bodyMd);
    }
  }

  const inputNodes = host.html.select(stmtHtml, ".input-specification");
  if (inputNodes.length > 0) {
    const md = cfHtmlToMd(inputNodes[0].html);
    if (md) mdParts.push("## Input\n\n" + md);
  }

  const outputNodes = host.html.select(stmtHtml, ".output-specification");
  if (outputNodes.length > 0) {
    const md = cfHtmlToMd(outputNodes[0].html);
    if (md) mdParts.push("## Output\n\n" + md);
  }

  const interactionNodes = host.html.select(stmtHtml, ".interaction");
  if (interactionNodes.length > 0) {
    const md = cfHtmlToMd(interactionNodes[0].html);
    if (md) mdParts.push("## Interaction\n\n" + md);
  }

  const noteNodes = host.html.select(stmtHtml, ".note");
  if (noteNodes.length > 0) {
    const md = cfHtmlToMd(noteNodes[0].html);
    if (md) mdParts.push("## Notes\n\n" + md);
  }

  // Paired samples from `.sample-tests`
  const samples = [];
  const inPres = host.html.select(stmtHtml, ".sample-tests .input pre");
  const outPres = host.html.select(stmtHtml, ".sample-tests .output pre");
  const count = Math.min(inPres.length, outPres.length);
  for (let i = 0; i < count; i++) {
    samples.push({
      input: extractCfSamplePre(inPres[i].html),
      output: extractCfSamplePre(outPres[i].html),
    });
  }

  return {
    problem_id: pid,
    title,
    url,
    raw_rating,
    normalized_rating: null,
    tags,
    statement_md: mdParts.length > 0 ? mdParts.join("\n\n") : null,
    samples,
  };
}

function buildContestProblemUrl(contestUrl, label) {
  if (typeof contestUrl !== "string" || typeof label !== "string") {
    return null;
  }
  const trimmedUrl = contestUrl.trim();
  const trimmedLabel = label.trim().toUpperCase();
  if (!trimmedLabel) {
    return null;
  }
  const m = trimmedUrl.match(
    /^https?:\/\/(?:www\.|m\.)?codeforces\.com\/(contest|gym)\/(\d+)(?:[/?#].*)?$/i
  );
  if (!m) {
    return null;
  }
  const kind = m[1].toLowerCase();
  const cid = m[2];
  return "https://codeforces.com/" + kind + "/" + cid + "/problem/" + trimmedLabel;
}

module.exports = {
  verify,
  syncAccount,
  syncSubmissions,
  fetchContests,
  parseProblemUrl,
  buildContestProblemUrl,
  fetchProblem,
};
