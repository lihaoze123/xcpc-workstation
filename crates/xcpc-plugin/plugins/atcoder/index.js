function fetchJson(url) {
  const res = host.http.fetch({ url, method: "GET" });
  if (res.status < 200 || res.status >= 300) {
    throw new Error("AtCoder HTTP " + res.status + " for " + url);
  }
  return JSON.parse(res.body);
}

function mapVerdict(result) {
  switch (result) {
    case "AC":
      return "AC";
    case "WA":
      return "WA";
    case "TLE":
      return "TLE";
    case "MLE":
      return "MLE";
    case "RE":
      return "RE";
    case "CE":
      return "CE";
    default:
      return "OTHER";
  }
}

function atcoderRank(rating) {
  if (rating == null) return null;
  if (rating < 400) return "gray";
  if (rating < 800) return "brown";
  if (rating < 1200) return "green";
  if (rating < 1600) return "cyan";
  if (rating < 2000) return "blue";
  if (rating < 2400) return "yellow";
  if (rating < 2800) return "orange";
  return "red";
}

function verify(ctx) {
  const handle = String((ctx && ctx.handle) || "").trim();
  if (!handle) {
    return { ok: false, message: "请输入 AtCoder 账号" };
  }
  try {
    const encoded = encodeURIComponent(handle);
    const res = host.http.fetch({
      url: "https://atcoder.jp/users/" + encoded + "/history/json",
      method: "GET",
    });
    if (res.status === 404) {
      return { ok: false, message: "未找到该 AtCoder 账号" };
    }
    if (res.status !== 200) {
      return { ok: false, message: "AtCoder HTTP " + res.status };
    }
    const data = JSON.parse(res.body);
    if (!Array.isArray(data)) {
      return { ok: false, message: "Unexpected history response" };
    }
    if (data.length === 0) {
      // AtCoder returns HTTP 200 `[]` on `/history/json` for non-existent users;
      // verify existence against the user profile page (HTTP 404 when absent).
      const profile = host.http.fetch({
        url: "https://atcoder.jp/users/" + encoded,
        method: "GET",
      });
      if (profile.status === 404) {
        return { ok: false, message: "未找到该 AtCoder 账号" };
      }
      if (profile.status !== 200) {
        return { ok: false, message: "AtCoder 服务暂时不可用，请稍后重试" };
      }
    }
    return { ok: true, handle };
  } catch (e) {
    return { ok: false, message: String(e && e.message ? e.message : e) };
  }
}

function syncAccount(ctx) {
  const handle = String((ctx && ctx.handle) || "").trim();
  const rows = fetchJson(
    "https://atcoder.jp/users/" + encodeURIComponent(handle) + "/history/json"
  );

  const rating_history = [];
  let currentRating = null;
  let maxRating = null;

  for (const row of rows) {
    // Algorithm rating only: skip Heuristic contests (ContestType === 1 or ahc prefix).
    if (row.ContestType === 1) {
      continue;
    }
    const screenName = String(row.ContestScreenName || "");
    if (/^ahc\d+/i.test(screenName)) {
      continue;
    }
    if (!row.IsRated) {
      continue;
    }
    const newRating = Number(row.NewRating || 0);
    const oldRating = Number(row.OldRating || 0);
    const contestId = screenName.split(".")[0] || String(row.ContestName || "");
    const endMs = Date.parse(String(row.EndTime || ""));
    const at = Number.isFinite(endMs) ? Math.floor(endMs / 1000) : 0;

    currentRating = newRating;
    if (maxRating == null || newRating > maxRating) {
      maxRating = newRating;
    }

    rating_history.push({
      contest_id: contestId,
      contest_name: String(row.ContestName || contestId),
      rating_before: oldRating,
      rating_after: newRating,
      rank: row.Place != null ? Number(row.Place) : null,
      at,
    });
  }

  return {
    handle,
    rating: currentRating,
    max_rating: maxRating,
    rank: atcoderRank(currentRating),
    rating_history,
  };
}

const ATCODER_PAGE_SIZE = 500;
const ATCODER_MAX_PAGES = 100;

function syncSubmissions(ctx, cursor) {
  const handle = String((ctx && ctx.handle) || "").trim();
  const initialFrom = cursor != null && cursor !== "" ? Number(cursor) : 0;
  let fromSecond = Number.isFinite(initialFrom) && initialFrom >= 0 ? initialFrom : 0;

  const collectedRows = [];
  const seenIds = new Set();
  let maxEpoch = fromSecond;

  for (let page = 0; page < ATCODER_MAX_PAGES; page++) {
    const rows = fetchJson(
      "https://kenkoooo.com/atcoder/atcoder-api/v3/user/submissions?user=" +
        encodeURIComponent(handle) +
        "&from_second=" +
        fromSecond
    );
    if (!Array.isArray(rows) || rows.length === 0) {
      break;
    }

    let newCount = 0;
    let pageMaxEpoch = fromSecond;
    for (const row of rows) {
      const id = String(row.id);
      if (seenIds.has(id)) {
        continue;
      }
      seenIds.add(id);
      newCount++;
      const epoch = Number(row.epoch_second || 0);
      if (epoch > pageMaxEpoch) {
        pageMaxEpoch = epoch;
      }
      if (epoch > maxEpoch) {
        maxEpoch = epoch;
      }
      collectedRows.push(row);
    }

    if (rows.length < ATCODER_PAGE_SIZE || newCount === 0) {
      break;
    }
    // Advance to pageMaxEpoch (not +1) so submissions sharing the boundary second are never dropped;
    // `seenIds` deduplicates any overlap on the next page.
    fromSecond = pageMaxEpoch;
  }

  let problemsMap = {};
  let modelsMap = {};
  if (collectedRows.length > 0) {
    try {
      const problems = fetchJson("https://kenkoooo.com/atcoder/resources/problems.json");
      if (Array.isArray(problems)) {
        for (const p of problems) {
          problemsMap[p.id] = p;
        }
      }
    } catch (_) {}

    try {
      const models = fetchJson("https://kenkoooo.com/atcoder/resources/problem-models.json");
      if (models && typeof models === "object") {
        modelsMap = models;
      }
    } catch (_) {}
  }

  const submissions = [];
  for (const row of collectedRows) {
    const epoch = Number(row.epoch_second || 0);
    const pid = String(row.problem_id || "");
    const cid = row.contest_id ? String(row.contest_id) : null;
    const pmeta = problemsMap[pid] || {};
    const pmodel = modelsMap[pid] || {};
    const raw_rating =
      typeof pmodel.difficulty === "number" && Number.isFinite(pmodel.difficulty)
        ? pmodel.difficulty
        : null;

    submissions.push({
      submission_id: String(row.id),
      handle,
      contest_id: cid,
      problem_index: pmeta.problem_index ? String(pmeta.problem_index) : null,
      problem_key: pid,
      problem_title: String(pmeta.title || pmeta.name || pid),
      problem_url: cid
        ? "https://atcoder.jp/contests/" + cid + "/tasks/" + pid
        : null,
      raw_rating,
      tags: [],
      verdict: mapVerdict(row.result),
      language: row.language ? String(row.language) : null,
      submitted_at: epoch,
    });
  }

  const next_cursor = collectedRows.length > 0 ? String(maxEpoch) : cursor || null;
  return { submissions, next_cursor };
}

function parseDurationToSeconds(text) {
  const m = String(text || "").trim().match(/^(\d+):(\d+)$/);
  if (!m) return 0;
  return Number(m[1]) * 3600 + Number(m[2]) * 60;
}

function fetchContests(_ctx) {
  // Prefer official AtCoder contests page via host.html.select; fallback to Kenkoooo contests.json.
  try {
    const res = host.http.fetch({ url: "https://atcoder.jp/contests/", method: "GET" });
    if (res.status === 200 && res.body) {
      const rows = host.html.select(
        res.body,
        "#contest-table-upcoming tbody tr, #contest-table-action tbody tr"
      );
      if (rows.length > 0) {
        const contests = [];
        for (const row of rows) {
          const cells = host.html.select("<table><tr>" + row.html + "</tr></table>", "td");
          if (cells.length < 3) continue;
          const timeText = cells[0].text.trim();
          const links = host.html.select(cells[1].html, "a");
          if (links.length === 0) continue;
          const href = links[0].attrs.href || "";
          const name = links[0].text.trim();
          const cidMatch = href.match(/\/contests\/([^/?#]+)/);
          const contest_id = cidMatch ? cidMatch[1] : name;
          const parsedMs = Date.parse(timeText.replace(" ", "T"));
          if (!Number.isFinite(parsedMs)) continue;
          const start_time = Math.floor(parsedMs / 1000);
          const duration_sec = parseDurationToSeconds(cells[2].text);
          contests.push({
            contest_id,
            name,
            start_time,
            duration_sec,
            format: "AtCoder",
            url: href.startsWith("http") ? href : "https://atcoder.jp" + href,
          });
        }
        if (contests.length > 0) {
          contests.sort((a, b) => a.start_time - b.start_time);
          return contests;
        }
      }
    }
  } catch (_) {}

  const list = fetchJson("https://kenkoooo.com/atcoder/resources/contests.json");
  const nowSec = Math.floor(Date.now() / 1000);
  const upcoming = [];
  for (const c of list) {
    const start = Number(c.start_epoch_second || 0);
    const dur = Number(c.duration_second || 0);
    if (start + dur >= nowSec) {
      upcoming.push({
        contest_id: String(c.id),
        name: String(c.title || c.id),
        start_time: start,
        duration_sec: dur,
        format: "AtCoder",
        url: "https://atcoder.jp/contests/" + c.id,
      });
    }
  }
  upcoming.sort((a, b) => a.start_time - b.start_time);
  return upcoming;
}

function parseProblemUrl(rawUrl) {
  if (typeof rawUrl !== "string") {
    return null;
  }
  const trimmed = rawUrl.trim();
  const m = trimmed.match(
    /^https?:\/\/atcoder\.jp\/contests\/([^/?#]+)\/tasks\/([^/?#]+)(?:[/?#].*)?$/i
  );
  if (!m) {
    return null;
  }
  const contest_id = m[1];
  const problem_id = m[2];
  const suffixMatch = problem_id.match(/_([A-Za-z0-9]+)$/);
  const problem_index = suffixMatch ? suffixMatch[1].toUpperCase() : null;
  return {
    platform: "atcoder",
    problem_id,
    contest_id,
    problem_index,
    url: trimmed,
  };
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

function resolveAtCoderUrl(href) {
  const s = String(href || "").trim();
  if (!s) return "";
  if (/^https?:\/\//i.test(s)) return s;
  if (s.startsWith("//")) return "https:" + s;
  if (s.startsWith("/")) return "https://atcoder.jp" + s;
  return "https://atcoder.jp/" + s;
}

function atcoderHtmlToMd(html) {
  if (!html) return "";
  let s = String(html);
  // Strip script/style/copy-button boilerplate inside AtCoder sections
  s = s.replace(/<script[\s\S]*?<\/script>/gi, "");
  s = s.replace(/<style[\s\S]*?<\/style>/gi, "");
  s = s.replace(/<span[^>]*class="[^"]*btn-copy[^"]*"[^>]*>[\s\S]*?<\/span>/gi, "");

  // Protect <pre> blocks first.
  // AtCoder's Input/Output format `<pre>` blocks contain `<var>...</var>` LaTeX formulas:
  // render those as formatted math lines (blockquote + hard line breaks) rather than raw
  // fenced code blocks so `\mathrm{case}_1` / `\vdots` render as real math.
  const preBlocks = [];
  s = s.replace(/<pre[^>]*>([\s\S]*?)<\/pre>/gi, (_, inner) => {
    const token = "\u0000PRE" + preBlocks.length + "\u0000";
    if (/<var\b/i.test(inner)) {
      const converted = decodeHtmlEntities(
        inner
          .replace(/<var[^>]*>([\s\S]*?)<\/var>/gi, (__, v) => {
            const tex = decodeHtmlEntities(v.replace(/<[^>]+>/g, "")).trim();
            return tex ? "$" + tex + "$" : "";
          })
          .replace(/<br\s*\/?>/gi, "\n")
          .replace(/<[^>]+>/g, "")
      )
        .replace(/\r\n/g, "\n")
        .replace(/^\n+|\n+$/g, "");
      const lines = converted.split("\n").map((line) => "> " + line.trimEnd() + "  ");
      preBlocks.push("\n" + lines.join("\n") + "\n");
    } else {
      const text = decodeHtmlEntities(inner.replace(/<[^>]+>/g, "")).replace(/\r\n/g, "\n");
      preBlocks.push("\n```\n" + text.replace(/^\n+|\n+$/g, "") + "\n```\n");
    }
    return token;
  });

  // AtCoder wraps all TeX formulas in <var>...</var>
  s = s.replace(/<var[^>]*>([\s\S]*?)<\/var>/gi, (_, inner) => {
    const tex = decodeHtmlEntities(inner.replace(/<[^>]+>/g, "")).trim();
    return tex ? "$" + tex + "$" : "";
  });

  // Images & links
  s = s.replace(/<img[^>]*src=["']([^"']+)["'][^>]*>/gi, (_, src) => {
    return "![](" + resolveAtCoderUrl(src) + ")";
  });
  s = s.replace(/<a[^>]*href=["']([^"']+)["'][^>]*>([\s\S]*?)<\/a>/gi, (_, href, text) => {
    const label = decodeHtmlEntities(text.replace(/<[^>]+>/g, "")).trim();
    const target = resolveAtCoderUrl(href);
    return label ? "[" + label + "](" + target + ")" : target;
  });

  // Inline formatting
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
  s = s.replace(/<\/(?:p|div|blockquote|h[1-6]|section)>/gi, "\n\n");
  s = s.replace(/<[^>]+>/g, "");
  s = decodeHtmlEntities(s);

  // Restore <pre> blocks
  for (let i = 0; i < preBlocks.length; i++) {
    s = s.replace("\u0000PRE" + i + "\u0000", preBlocks[i]);
  }

  return s
    .replace(/\r\n/g, "\n")
    .replace(/[ \t]+\n/g, "\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

function getAtCoderProblemModelRating(problemId) {
  const cacheKey = "atcoder_model_rating:" + problemId;
  try {
    const cached = host.kv.get(cacheKey);
    if (cached && typeof cached === "object" && Number.isFinite(cached.ts)) {
      if (Date.now() - cached.ts < 6 * 3600 * 1000) {
        return typeof cached.rating === "number" ? cached.rating : null;
      }
    }
  } catch (_) {}
  try {
    const models = fetchJson("https://kenkoooo.com/atcoder/resources/problem-models.json");
    if (models && typeof models === "object" && models[problemId]) {
      const m = models[problemId];
      const rating = typeof m.difficulty === "number" ? Math.round(m.difficulty) : null;
      try {
        host.kv.set(cacheKey, { ts: Date.now(), rating });
      } catch (_) {}
      return rating;
    }
  } catch (_) {}
  return null;
}

function inferAtCoderContestId(problemId) {
  const idx = problemId.lastIndexOf("_");
  if (idx > 0) {
    return problemId.slice(0, idx).replace(/_/g, "-");
  }
  return null;
}

function fetchProblem(_ctx, problemId) {
  const pid = String(problemId || "").trim();
  if (!pid) return null;

  let contestId = inferAtCoderContestId(pid);
  // Some AtCoder contests use underscores in contest_id (e.g. `typical90_a` -> `typical90`,
  // `abc350_a` -> `abc350`, `code_festival_2017_quala_a` -> `code-festival-2017-quala`).
  // Try inferred contestId first, and if 404, try raw prefix before last `_`.
  let html = null;
  let canonicalUrl = null;
  const candidates = [];
  if (contestId) candidates.push(contestId);
  const rawIdx = pid.lastIndexOf("_");
  if (rawIdx > 0) {
    const rawCid = pid.slice(0, rawIdx);
    if (rawCid && !candidates.includes(rawCid)) candidates.push(rawCid);
  }

  for (const cid of candidates) {
    const url = "https://atcoder.jp/contests/" + encodeURIComponent(cid) + "/tasks/" + encodeURIComponent(pid);
    try {
      const res = host.http.fetch({ url, method: "GET" });
      if (res.status >= 200 && res.status < 300 && res.body) {
        html = res.body;
        canonicalUrl = url;
        contestId = cid;
        break;
      }
    } catch (_) {}
  }

  const raw_rating = getAtCoderProblemModelRating(pid);
  if (!html) {
    return {
      problem_id: pid,
      title: pid,
      url: canonicalUrl,
      raw_rating,
      normalized_rating: null,
      tags: [],
      statement_md: null,
      samples: [],
    };
  }

  // Extract title from span.h2 (strip leading "A - " prefix and "Editorial" link text)
  let title = pid;
  const h2s = host.html.select(html, "span.h2");
  if (h2s.length > 0) {
    let rawTitle = String(h2s[0].html || "")
      .replace(/<a[^>]*>[\s\S]*?<\/a>/gi, "")
      .replace(/<[^>]+>/g, "");
    rawTitle = decodeHtmlEntities(rawTitle).replace(/\s+/g, " ").trim();
    rawTitle = rawTitle.replace(/^[A-Za-z0-9]+\s*-\s*/, "").trim();
    if (rawTitle) title = rawTitle;
  } else {
    const titles = host.html.select(html, "title");
    if (titles.length > 0) {
      const rawTitle = decodeHtmlEntities(titles[0].text || "")
        .replace(/^[A-Za-z0-9]+\s*-\s*/, "")
        .trim();
      if (rawTitle) title = rawTitle;
    }
  }

  // Pick English statement when present, else Japanese, else full #task-statement
  let stmtBlocks = host.html.select(html, "#task-statement .lang-en");
  if (stmtBlocks.length === 0) {
    stmtBlocks = host.html.select(html, "#task-statement .lang-ja");
  }
  if (stmtBlocks.length === 0) {
    stmtBlocks = host.html.select(html, "#task-statement");
  }

  const mdParts = [];
  const sampleInputs = {};
  const sampleOutputs = {};
  const sampleNotes = [];

  if (stmtBlocks.length > 0) {
    const sections = host.html.select(stmtBlocks[0].html, "section");
    for (const sec of sections) {
      const h3s = host.html.select(sec.html, "h3");
      const headingRaw = h3s.length > 0 ? decodeHtmlEntities(h3s[0].text || "").trim() : "";
      const bodyHtml = String(sec.html || "").replace(/<h3[^>]*>[\s\S]*?<\/h3>/i, "");

      const inMatch = headingRaw.match(/^(?:Sample\s+Input|入力例)\s*(\d+)/i);
      if (inMatch) {
        const idx = Number(inMatch[1]);
        const pres = host.html.select(bodyHtml, "pre");
        if (pres.length > 0) {
          sampleInputs[idx] = decodeHtmlEntities(pres[0].text || "").replace(/\r\n/g, "\n");
        }
        const restHtml = bodyHtml.replace(/<pre[^>]*>[\s\S]*?<\/pre>/i, "");
        const noteMd = atcoderHtmlToMd(restHtml);
        if (noteMd) sampleNotes.push(noteMd);
        continue;
      }

      const outMatch = headingRaw.match(/^(?:Sample\s+Output|出力例)\s*(\d+)/i);
      if (outMatch) {
        const idx = Number(outMatch[1]);
        const pres = host.html.select(bodyHtml, "pre");
        if (pres.length > 0) {
          sampleOutputs[idx] = decodeHtmlEntities(pres[0].text || "").replace(/\r\n/g, "\n");
        }
        const restHtml = bodyHtml.replace(/<pre[^>]*>[\s\S]*?<\/pre>/i, "");
        const noteMd = atcoderHtmlToMd(restHtml);
        if (noteMd) sampleNotes.push("**Sample " + idx + "**: " + noteMd);
        continue;
      }

      const md = atcoderHtmlToMd(bodyHtml);
      if (!md) continue;

      if (/^(?:Problem\s+Statement|問題文)$/i.test(headingRaw) || !headingRaw) {
        mdParts.push(md);
      } else if (/^(?:Constraints|制約)$/i.test(headingRaw)) {
        mdParts.push("## Constraints\n\n" + md);
      } else if (/^(?:Input|入力)$/i.test(headingRaw)) {
        mdParts.push("## Input\n\n" + md);
      } else if (/^(?:Output|出力)$/i.test(headingRaw)) {
        mdParts.push("## Output\n\n" + md);
      } else if (/^(?:Notes?|注記|注意)$/i.test(headingRaw)) {
        mdParts.push("## Notes\n\n" + md);
      } else {
        mdParts.push("## " + headingRaw + "\n\n" + md);
      }
    }
  }

  if (sampleNotes.length > 0) {
    mdParts.push("## Notes\n\n" + sampleNotes.join("\n\n"));
  }

  const sampleNums = Object.keys(sampleInputs)
    .map(Number)
    .filter((k) => Object.prototype.hasOwnProperty.call(sampleOutputs, k))
    .sort((a, b) => a - b);
  const samples = sampleNums.map((k) => ({
    input: sampleInputs[k],
    output: sampleOutputs[k],
  }));

  const statement_md = mdParts.length > 0 ? mdParts.join("\n\n") : null;

  return {
    problem_id: pid,
    title,
    url: canonicalUrl,
    raw_rating,
    normalized_rating: null,
    tags: [],
    statement_md,
    samples,
  };
}

function buildContestProblemUrl(contestUrl, label) {
  if (typeof contestUrl !== "string" || typeof label !== "string") {
    return null;
  }
  const trimmedUrl = contestUrl.trim();
  const trimmedLabel = label.trim().toLowerCase();
  if (!trimmedLabel) {
    return null;
  }
  const m = trimmedUrl.match(
    /^https?:\/\/atcoder\.jp\/contests\/([^/?#]+)(?:[/?#].*)?$/i
  );
  if (!m) {
    return null;
  }
  const cid = m[1].toLowerCase();
  const taskPrefix = cid.replace(/-/g, "_");
  return "https://atcoder.jp/contests/" + cid + "/tasks/" + taskPrefix + "_" + trimmedLabel;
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
