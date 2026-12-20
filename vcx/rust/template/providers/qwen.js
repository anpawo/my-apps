'use strict';
(() => {
  const NAME = 'qwen';
  const LABEL = 'Qwen';

  // The host and port of a URL, as a connection is named.
  function authority(url) {
    const rest = String(url).split('://').slice(1).join('://');
    return rest.split(/[/?#]/)[0] || String(url);
  }

  // Only the local models he has: the endpoint Qwen talks to (Qwen itself, unless he deleted it) and the servers he
  // added, each with the state of its service. The PC's other services stay out of the sheet until he adds one.
  function connections(known, { meta, kept, fact, entry, choice, act }) {
    const qwen = known[NAME] || {}, live = window.vcxProviders.nameOf(meta) === NAME;
    // A window that does not run Qwen shows what its last Qwen window read (`providerModels`, remembered per provider).
    const read = live ? meta : ((meta.providerModels || {})[NAME] || {});
    const base = url => String(url).replace(/\/(v1\/chat\/completions|api\/chat)$/, '').replace(/\/+$/, '');
    const servers = qwen.servers || [];
    const mine = kept(known, NAME).removed ? '' : base(qwen.url || '');
    const services = (read.modelServices || []).filter(service => service && service.url);
    // The endpoint Qwen is set to has its block even before any window read what it serves.
    if (mine && !services.some(service => base(service.url) === mine)) services.unshift({ name: authority(qwen.url), url: qwen.url, answering: false, models: [], unread: true });
    for (const url of servers) {
      if (!services.some(service => base(service.url) === base(url))) services.push({ name: authority(url), url, answering: false, models: [], unread: true });
    }
    return services.filter(service => base(service.url) === mine || servers.some(url => base(url) === base(service.url))).map(service => {
      const used = base(service.url) === mine;
      // Qwen is the endpoint it runs on; another server goes by the URL he added it under.
      const id = used ? NAME : servers.find(url => base(url) === base(service.url)), own = kept(known, id);
      const told = [fact('Endpoint', service.url, true)];
      // The model is the model pill's to set: the block only tells which one runs.
      if (used) told.push(fact('Proxy', qwen.proxy || 'None'), fact('Model', qwen.model || ''));
      const settings = used ? [entry('Endpoint', { value: service.url }, url => url && url !== service.url && `/qwen url ${url}`),
        entry('Proxy', { value: qwen.proxy || '', placeholder: 'None' }, proxy => `/qwen proxy ${proxy || 'none'}`)] : [choice('Endpoint', 'Use this one', () => act(`/qwen url ${service.url}`))];
      const side = used ? 'In use' : service.answering ? 'Answering' : service.unread ? 'Not read yet' : 'No answer';
      // Its row in Models names the model and the server it runs on, which says all its hover would.
      const title = used && qwen.model ? `${window.vcxModels.name(qwen.model)} · ${service.name}` : undefined;
      return { id, name: own.name || `${LABEL} · ${service.name}`, provider: LABEL, enabled: own.enabled !== false, side, told, settings, title };
    });
  }

  window.vcxProviders.add({
    name: NAME,
    label: LABEL,
    logo: 'logos/qwen.svg',
    harness: null,
    short: 'Qwen',
    color: '51, 97, 209',
    makers: [],
    isDefault: false,
    namesOwnTurns: false,
    local: true,
    usage: false,
    fallbackEffort: 'off',
    signIn: false,
    tokenHint: null,
    leavesWork: false,
    settingsCommand: ['qwen', 'Configure url, proxy, or model'],
    connections,
    add: ({ entry }) => [entry('Local model', { placeholder: 'URL of a service to talk to', verb: 'Add' }, url => url && `/qwen server add ${url}`)],
  });
})();
