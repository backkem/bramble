const add = (text) => visit("/api/notes", { method: "POST", body: text });
const all = async () => (await visit("/api/notes")).json();

test("a note is kept, and goes when it is removed", async () => {
  const { id } = await (await add(" milk ")).json();
  equal(await all(), [{ id, text: "milk" }]);
  await visit(`/api/notes?id=${id}`, { method: "DELETE" });
  equal(await all(), []);
});

test("an empty note is refused", async () => {
  equal((await add(" ")).status, 400);
  equal(await all(), []);
});
