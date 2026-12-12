// An invented demo plugin for the phase-8 screenshots: it waits for the person's yes.
const plugin = {
  async activate({ api }) {
    api.schedule.every(60, async () => null);
  },
};
export default plugin;
