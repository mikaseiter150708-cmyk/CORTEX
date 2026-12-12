// An invented demo plugin for the phase-8 screenshots: asks for network rights (it is never granted).
const plugin = {
  async activate({ api }) {
    api.commands.register({ id: "link-check.run", title: "Check saved links", run: async () => null });
  },
};
export default plugin;
