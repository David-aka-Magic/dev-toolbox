import { derived } from 'svelte/store';
import type { Command, Step } from '$lib/stores/commandStore';
import { showNotice } from '$lib/stores/noticeStore';
import { PORT_REASONS, endPort, openPorts, portDetails, portKey, portName, portsError, refreshPorts } from '$lib/stores/portStore';
import { lookedUp } from './lists';

const freePortStep = (): Step => ({
  title: 'Free a port',
  placeholder: 'Type a port or a program',
  // What was there before isn't shown meanwhile, as it can be another program's by now.
  list: derived([lookedUp(() => refreshPorts().then(() => [])), openPorts, portsError], ([$looked, $ports, $error]) => {
    if (!$looked) return null;
    if ($error) return $error;
    const free = $ports.filter((p) => !PORT_REASONS[p.owner]);
    if (!free.length) return 'None of your programs are listening on a port.';
    return free.map((p): Command => ({
      id: `port:${portKey(p)}`,
      title: `${p.port} · ${portName(p)}`,
      group: 'Ports',
      detail: portDetails(p),
      keywords: `${p.arguments} ${p.pid}`,
      run: async () => {
        if (await endPort(p)) showNotice({ text: `Port ${p.port} is free.` });
      },
    }));
  }),
});

export const freePortCommand: Command = {
  id: 'system:free-port',
  title: 'Free a port…',
  group: 'System Monitor',
  keywords: 'kill end stop program process localhost',
  next: freePortStep,
};
