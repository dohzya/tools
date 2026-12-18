import { assertEquals } from "@std/assert";

Deno.test("release config pins Cliffy command for compiled wl run", async () => {
  const configUrl = new URL("../deno.json", import.meta.url);
  const config = JSON.parse(await Deno.readTextFile(configUrl));

  assertEquals(
    config.imports["@cliffy/command"],
    "jsr:@cliffy/command@1.0.0-rc.8",
  );
  assertEquals(
    config.imports["@cliffy/command/completions"],
    "jsr:@cliffy/command@1.0.0-rc.8/completions",
  );
  assertEquals(
    config.imports["@cliffy/prompt/select"],
    "jsr:@cliffy/prompt@1.0.0-rc.8/select",
  );
});

Deno.test("bundle release includes every CLI tool", async () => {
  const workflowUrl = new URL(
    "../../../.github/workflows/release-bundle.yml",
    import.meta.url,
  );
  const workflow = await Deno.readTextFile(workflowUrl);

  for (const tool of ["wl", "md", "recap", "dz-review"]) {
    assertEquals(workflow.includes(`download_tool ${tool}`), true);
    assertEquals(workflow.includes(`brew install dohzya/tools/${tool}`), true);
  }
});
