// Cloudflare Pages Worker (also mounted locally by Vite dev & preview).
// Proxies public Trade2 listings, WeGame PoE2 shares and allowlisted PoB2 shortlinks.

import { handleTradeRequest } from "./trade.mjs";
import { BuildLinkError, UPSTREAM_FAILED, buildCodeTarget, fetchBuildCode } from "./build-import.mjs";

const WEGAME_API = "https://www.wegame.com.cn/api/v1/wegame.pallas.poe2.Profile/";
const LIMIT = 4 * 1024 * 1024;
const API_NO_STORE = {
  "x-content-type-options": "nosniff",
  "cache-control": "no-store",
};

export function shareKey(input) {
  const url = new URL(input.trim());
  if (
    url.protocol !== "https:" ||
    url.hostname !== "www.wegame.com.cn" ||
    url.port ||
    url.username ||
    url.password ||
    (url.pathname !== "/helper/poe2/" && url.pathname !== "/helper/poe2")
  ) {
    throw new Error("Expected a WeGame PoE2 share URL.");
  }
  const match = /^#\/share\/([A-Za-z0-9_-]{16,256})\/?(?:\?[^#]*)?$/.exec(url.hash);
  if (!match) throw new Error("Invalid WeGame share code.");
  return match[1];
}

async function readJson(response, limit = LIMIT) {
  if (!response.body) throw new Error("Empty response.");
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let size = 0;
  let text = "";
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > limit) throw Object.assign(new Error("Response is too large."), { tooLarge: true });
      text += decoder.decode(value, { stream: true });
    }
    try {
      return JSON.parse(text + decoder.decode());
    } catch {
      throw shareError("Malformed JSON response.", "invalid_response");
    }
  } finally {
    await reader.cancel();
  }
}

// Keep calculation & display fields only; strip account identifiers, character names, and share tokens.
function itemFields(item, depth = 0) {
  if (!item || typeof item !== "object" || depth > 8) throw new Error("Invalid WeGame item.");
  const keys = [
    "baseType",
    "typeLine",
    "name",
    "frameType",
    "frameTypeId",
    "rarity",
    "ilvl",
    "inventoryId",
    "x",
    "properties",
    "requirements",
    "weaponRequirements",
    "grantedSkills",
    "implicitMods",
    "explicitMods",
    "runeMods",
    "bondedMods",
    "utilityMods",
    "enchantMods",
    "craftedMods",
    "fracturedMods",
    "desecratedMods",
    "mutatedMods",
    "corrupted",
    "doubleCorrupted",
    "duplicated",
    "sanctified",
    "foreseeing",
    "isRelic",
    "unmodifiable",
    "tamedBeastProperties",
    "support",
    "socket",
    "sockets",
  ];
  const result = Object.fromEntries(keys.filter((k) => k in item).map((k) => [k, item[k]]));
  if (Array.isArray(item.socketedItems)) {
    result.socketedItems = item.socketedItems.map((i) => itemFields(i, depth + 1));
  }
  return result;
}

const shareError = (message, linkCode) => Object.assign(new Error(message), { linkCode });

function isWeGameUpstreamError(result, roleLoaded = false) {
  const code = result?.error_code;
  const message = typeof result?.error_message === "string" ? result.error_message : "";
  return (
    code === 8000014 ||
    /\b(?:WG_COMM_ERR_\w+|RequestFail)\b/.test(message) ||
    (roleLoaded && code === 8000114 && /\bstatus\[5\d\d\]/.test(message))
  );
}

export async function fetchShare(url, fetcher = fetch) {
  const code = shareKey(url);
  const methods = ["GetRoleInfo", "GetEquipments", "GetTalentTree", "GetJewels", "GetSkills"];
  const callMethod = async (method) => {
    const response = await fetcher(WEGAME_API + method, {
      method: "POST",
      redirect: "manual",
      credentials: "omit",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ share_code: code, area: 0, from_src: "poe2_helper" }),
      signal: AbortSignal.timeout(15000),
    });
    if (!response.ok) {
      await response.body?.cancel();
      throw shareError(`WeGame ${method}: HTTP ${response.status}.`, "upstream");
    }
    return readJson(response);
  };
  const responses = await Promise.all(methods.map(callMethod));
  const roleOk = responses[0]?.result?.error_code === 0;
  const retryIndices = responses.reduce((acc, data, i) => {
    if (
      data &&
      typeof data === "object" &&
      data.result &&
      typeof data.result === "object" &&
      data.result.error_code !== 0 &&
      isWeGameUpstreamError(data.result, i > 0 && roleOk)
    ) {
      acc.push(i);
    }
    return acc;
  }, []);
  if (retryIndices.length > 0 && (roleOk || retryIndices.includes(0))) {
    const retried = await Promise.all(retryIndices.map((i) => callMethod(methods[i])));
    for (let k = 0; k < retryIndices.length; k++) {
      responses[retryIndices[k]] = retried[k];
    }
  }
  for (let i = 0; i < methods.length; i++) {
    const data = responses[i];
    if (!data || typeof data !== "object" || !data.result || typeof data.result !== "object") {
      throw shareError(`WeGame ${methods[i]} returned an unexpected response.`, "invalid_response");
    }
    if (data.result.error_code === 0) continue;
    if (isWeGameUpstreamError(data.result, i > 0)) {
      throw shareError(`WeGame ${methods[i]} failed due to an upstream error.`, "upstream");
    }
    if (typeof data.result.error_code !== "number") {
      throw shareError(`WeGame ${methods[i]} returned an unexpected response.`, "invalid_response");
    }
    throw shareError(
      `WeGame ${methods[i]} failed; the share may have expired or been made private.`,
      "not_found",
    );
  }
  const [role, equipment, tree, jewels, skills] = responses;
  if (
    !role.role ||
    !Array.isArray(equipment.equipments) ||
    !tree.talent_tree ||
    !Array.isArray(skills.skills) ||
    typeof jewels.jewel_data !== "string"
  ) {
    throw shareError("Incomplete WeGame share response.", "invalid_response");
  }
  return {
    format: "wegame",
    version: 1,
    role: { level: role.role.level, class_name: role.role.class_name },
    equipments: equipment.equipments.map((i) => itemFields(i)),
    talent_tree: tree.talent_tree,
    jewel_data: jewels.jewel_data,
    skills: skills.skills.map((i) => itemFields(i)),
  };
}

export async function handleImportRequest(request) {
  const url = new URL(request.url);
  if (url.pathname === "/api/import/build-code") {
    if (request.method !== "POST") {
      return new Response("Method not allowed", {
        status: 405,
        headers: { ...API_NO_STORE, allow: "POST" },
      });
    }
    const origin = request.headers.get("origin");
    if (origin && origin !== url.origin) {
      return new Response("Forbidden", { status: 403, headers: API_NO_STORE });
    }
    let input;
    try {
      input = (await readJson(request, 4096)).url;
      if (typeof input !== "string") throw new BuildLinkError("invalid_url");
      buildCodeTarget(input);
    } catch (error) {
      return Response.json(
        { error_code: error instanceof BuildLinkError ? error.code : "invalid_url" },
        { status: 400, headers: API_NO_STORE },
      );
    }
    try {
      return Response.json({ code: await fetchBuildCode(input) }, { headers: API_NO_STORE });
    } catch (error) {
      return Response.json(
        { error_code: error instanceof BuildLinkError ? error.code : "network" },
        {
          status: error instanceof BuildLinkError ? error.status : UPSTREAM_FAILED,
          headers: API_NO_STORE,
        },
      );
    }
  }
  if (url.pathname === "/api/import/wegame") {
    if (request.method !== "POST") {
      return new Response("Method not allowed", {
        status: 405,
        headers: { ...API_NO_STORE, allow: "POST" },
      });
    }
    const origin = request.headers.get("origin");
    if (origin && origin !== url.origin) {
      return new Response("Forbidden", { status: 403, headers: API_NO_STORE });
    }
    let input;
    try {
      input = (await readJson(request, 2048)).url;
      shareKey(input);
    } catch {
      return Response.json(
        { error: "Invalid WeGame PoE2 share URL.", error_code: "invalid_url" },
        { status: 400, headers: API_NO_STORE },
      );
    }
    try {
      return Response.json(await fetchShare(input), { headers: API_NO_STORE });
    } catch (error) {
      const error_code =
        typeof error?.linkCode === "string"
          ? error.linkCode
          : error?.name === "TimeoutError"
            ? "timeout"
            : "upstream";
      const status = error_code === "not_found" ? 404 : UPSTREAM_FAILED;
      return Response.json(
        {
          error: "WeGame import failed.",
          error_code,
        },
        { status, headers: API_NO_STORE },
      );
    }
  }
  return null;
}

export async function handleApiRequest(request, fetcher = fetch) {
  const trade = await handleTradeRequest(
    request,
    { readJson, itemFields, headers: API_NO_STORE },
    fetcher,
  );
  return trade ?? handleImportRequest(request);
}

export default {
  async fetch(request, env) {
    const handled = await handleApiRequest(request);
    if (handled) return handled;
    const url = new URL(request.url);
    if (url.pathname.startsWith("/api/")) {
      return Response.json({ error: "Not found." }, { status: 404, headers: API_NO_STORE });
    }
    return env.ASSETS.fetch(request);
  },
};
