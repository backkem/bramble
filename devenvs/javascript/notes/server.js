host.serve(async (request) => {
  const { pathname } = new URL(request.url);
  if (pathname !== "/api/notes") return new Response("nothing here\n", { status: 404 });
  if (request.method === "POST") {
    const text = (await request.text()).trim();
    if (text === "") return new Response("write something first\n", { status: 400 });
    const id = `${Date.now()}-${crypto.randomUUID().slice(0, 8)}`;
    await store.put(`note/${id}`, text);
    return Response.json({ id }, { status: 201 });
  }
  if (request.method === "DELETE") {
    await store.remove(`note/${new URL(request.url).searchParams.get("id")}`);
    return new Response(null, { status: 204 });
  }
  const keys = await store.list("note/");
  const texts = await store.getMany(keys);
  return Response.json(keys.map((key, i) => ({ id: key.slice("note/".length), text: texts[i] })));
});
