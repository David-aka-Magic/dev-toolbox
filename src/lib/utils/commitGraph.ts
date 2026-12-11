/** A line in one row: from a lane at its top, to a lane at its bottom, or between one and the commit's dot. */
export type GraphLine = { part: 'through' | 'in' | 'out'; lane: number; color: number };

export type GraphRow = {
  /** The lane the commit's dot is in. */
  lane: number;
  color: number;
  lines: GraphLine[];
  /** How many lanes the row uses. */
  lanes: number;
};

/**
 * Where the dots and lines of a commit graph go. The commits are in the order they're shown,
 * each above its parents.
 *
 * Going down, each lane waits for a commit: the parent of the one its line came from. It
 * stays where it is until then, so that lines are straight.
 */
export function layOutGraph(commits: { hash: string; parents: string[] }[]): GraphRow[] {
  let waiting: ({ hash: string; color: number } | null)[] = [];
  let colors = 0;

  const freeLane = () => {
    const free = waiting.indexOf(null);
    return free >= 0 ? free : waiting.length;
  };

  return commits.map(({ hash, parents }) => {
    const lines: GraphLine[] = [];
    const found = waiting.findIndex((w) => w?.hash === hash);
    // Nothing leads to the last commit of a branch.
    const lane = found >= 0 ? found : freeLane();
    const color = waiting[lane]?.color ?? colors++;
    let lanes = Math.max(waiting.length, lane + 1);

    waiting.forEach((w, i) => {
      if (!w) return;
      const ends = w.hash === hash;
      lines.push({ part: ends ? 'in' : 'through', lane: i, color: w.color });
      if (ends) waiting[i] = null;
    });

    parents.forEach((parent, n) => {
      let to = waiting.findIndex((w) => w?.hash === parent);
      // The first parent goes on in the same lane, also when another waits for it already:
      // that's where one branched off, and they come together at the parent.
      if (n === 0) to = lane;
      else if (to < 0) to = freeLane();
      waiting[to] ??= { hash: parent, color: n === 0 ? color : colors++ };
      lines.push({ part: 'out', lane: to, color: waiting[to]!.color });
      lanes = Math.max(lanes, to + 1);
    });

    while (waiting.length && !waiting[waiting.length - 1]) waiting.pop();
    return { lane, color, lines, lanes };
  });
}
