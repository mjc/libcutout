(() => {
  const requested = new URLSearchParams(location.search).get('scene');
  const scene = ['euc-main','ride-tracking','tune','charging-map','ride-music-history'].includes(requested) ? requested : 'euc-main';
  const tabs = scene === 'ride-tracking' || scene === 'charging-map' || scene === 'ride-music-history' ? 'map' : scene === 'tune' ? 'tune' : 'ride';
  document.body.dataset.scene = scene;
  document.querySelectorAll('.tab').forEach(tab => tab.classList.toggle('active', tab.dataset.tab === tabs));
})();
