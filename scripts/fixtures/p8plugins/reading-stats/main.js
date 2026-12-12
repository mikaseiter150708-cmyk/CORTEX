// An invented demo plugin for the phase-8 screenshots: reads entries, shows a view.
const plugin = {
  async activate({ api, log }) {
    const page = await api.records.list({ authors: ["quoted"] });
    const books = new Map();
    for (const r of page.items) books.set(r.conversationId, (books.get(r.conversationId) ?? 0) + 1);
    const rows = [...books.values()].sort((a, b) => b - a).slice(0, 5)
      .map((n, i) => `<div class=r><span>Source ${i + 1}</span><b style="width:${n * 18}px"></b><i>${n}</i></div>`).join("");
    api.views.register({
      id: "week",
      title: "Quotes this week",
      html: `<style>body{background:#000;color:#fff;font:11px Inter,system-ui;margin:12px}.r{display:flex;align-items:center;gap:8px;height:20px}.r span{width:72px;color:#9a9aa6}.r b{height:6px;background:#7b5cff}.r i{font-style:normal;color:#9a9aa6}</style><div>${page.items.length} quoted entries</div>${rows}`,
    });
    api.commands.register({ id: "reading-stats.count", title: "Count quotes", run: async () => (await api.records.list({ authors: ["quoted"] })).items.length });
    log.info("view ready", { quotes: page.items.length });
  },
};
export default plugin;
