import { runRegex, type RegexRequest } from './regex';

self.onmessage = (e: MessageEvent<RegexRequest>) => {
  self.postMessage(runRegex(e.data));
};
