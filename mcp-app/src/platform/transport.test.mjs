import assert from "node:assert/strict";
import { afterEach, beforeEach, test } from "node:test";
import { httpRequest } from "./transport.js";

beforeEach(() => {
  globalThis.window = { location: { search: "" } };
});

afterEach(() => {
  delete globalThis.window;
});

test("knowledge space can read items and totals directly from paginated responses", async (t) => {
  const page = { total: 1, items: [{ id: 8, name: "产品资料" }] };
  t.mock.method(globalThis, "fetch", async () => Response.json(page));
  const result = await httpRequest({
    url: "/api/v1/knowledge/knowledge_base/",
    params: { page: 1, size: 100 },
  });
  assert.deepEqual(result, page);
});

test("download responses provide the Blob directly", async (t) => {
  t.mock.method(globalThis, "fetch", async () => new Response("文档内容"));
  const file = await httpRequest({ url: "/api/v1/knowledge/files/8/download", responseType: "blob" });
  assert.ok(file instanceof Blob);
  assert.equal(await file.text(), "文档内容");
});

test("DELETE keeps the conflict message and accepts an empty success", async (t) => {
  const options = { method: "DELETE", url: "/api/v1/knowledge/knowledge_base/8" };
  const message = "其他文件仍在复用解析结果";
  const fetch = t.mock.method(globalThis, "fetch", async () => Response.json({ error: message }, { status: 409 }));
  await assert.rejects(httpRequest(options), { message, status: 409 });
  fetch.mock.mockImplementation(async () => new Response(null, { status: 200 }));
  assert.equal(await httpRequest(options), undefined);
  fetch.mock.mockImplementation(async () => Response.json({ deleted: 1 }));
  assert.deepEqual(await httpRequest(options), { deleted: 1 });
});
