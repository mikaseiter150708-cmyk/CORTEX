// The example plugin of spec 02 §10.5, as written against `@cortex/plugin-api` v1
// (../plugin-api.d.ts). `main.js` next to it is this file bundled (types removed).
import type { PluginModule } from "@cortex/plugin-api";

// at most 120 characters, cut between words (a cut inside a word broke addresses: "https://…exam")
const short = (t: string): string =>
  t.length <= 120 ? t : `${t.slice(0, 120).replace(/\s+\S*$/, "")} …`;

const plugin: PluginModule = {
  async activate({ api, log }) {
    api.commands.register({
      id: "weekly-digest.run",
      title: "Write weekly digest",
      run: async () => {
        const since = new Date(Date.now() - 7 * 864e5).toISOString();
        const hits = await api.records.list({ from: since, authors: ["human"] });
        const ideas = hits.items.filter((r) => r.kind === "idea").map((r) => `- ${short(r.text)}`);
        await api.notes.create({ title: `Weekly digest ${since.slice(0, 10)}`,
          bodyMd: ideas.length ? ideas.join("\n") : "No new ideas this week." });
        log.info("digest written", { ideas: ideas.length });
      },
    });
  },
};
export default plugin;
