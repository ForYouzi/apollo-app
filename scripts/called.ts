/** Records of a test with the `names` that they get from core. Here it is the name they were given, else what tells them apart. */
export const called = (records: any[] = []) => records.map((one) => {
  const short = one.agent_name || one.pane_name || one.name || one.title || one.program?.name || one.address;
  return { names: { agent: short, short }, ...one };
});
