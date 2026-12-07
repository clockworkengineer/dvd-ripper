//! Embedded Web UI dashboard HTML and self-contained OpenAPI documentation viewer.

pub(crate) const EMBEDDED_DASHBOARD_HTML: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>DVD &amp; Blu-ray Ripper Appliance</title>
    <style>
        :root { --bg: #0f172a; --card: #1e293b; --accent: #38bdf8; --text: #f8fafc; --muted: #94a3b8; --success: #22c55e; --warning: #f59e0b; --danger: #ef4444; --border: #334155; }
        body { font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif; background: var(--bg); color: var(--text); margin: 0; padding: 2rem; }
        .container { max-width: 960px; margin: 0 auto; }
        .header { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 0.75rem; border-bottom: 1px solid var(--border); padding-bottom: 1rem; margin-bottom: 1.5rem; }
        .header-actions { display: flex; align-items: center; gap: 0.5rem; flex-wrap: wrap; }
        h1 { margin: 0; font-size: 1.5rem; color: var(--accent); }
        h2 { margin-top: 0; font-size: 1.15rem; }
        .badge { background: var(--success); color: #000; font-weight: bold; padding: 0.25rem 0.75rem; border-radius: 9999px; font-size: 0.8rem; }
        .badge-warn { background: var(--warning); color: #000; }
        .badge-danger { background: var(--danger); color: #fff; }
        .badge-muted { background: #64748b; color: #fff; }
        .card { background: var(--card); border-radius: 12px; padding: 1.5rem; margin-bottom: 1.5rem; box-shadow: 0 4px 6px -1px rgba(0,0,0,0.3); border: 1px solid rgba(148,163,184,0.12); }
        .btn { background: var(--accent); color: #000; border: none; padding: 0.55rem 1.05rem; border-radius: 8px; font-weight: bold; cursor: pointer; transition: opacity 0.2s, transform 0.1s; margin-right: 0.4rem; text-decoration: none; display: inline-flex; align-items: center; gap: 0.35rem; font-size: 0.9rem; }
        .btn:hover:not(:disabled) { opacity: 0.9; }
        .btn:disabled { opacity: 0.45; cursor: not-allowed; }
        .btn-danger { background: var(--danger); color: #fff; }
        .btn-secondary { background: #475569; color: #fff; }
        .btn-sm { padding: 0.32rem 0.68rem; font-size: 0.82rem; }
        .btn-active { background: var(--accent); color: #000; outline: 2px solid #bae6fd; }
        .input { padding: 0.55rem 0.75rem; border-radius: 8px; border: 1px solid var(--border); background: var(--bg); color: var(--text); font-size: 0.92rem; }
        .progress-bar { width: 100%; background: var(--border); height: 12px; border-radius: 6px; overflow: hidden; margin: 0.8rem 0; }
        .progress-fill { background: var(--accent); height: 100%; width: 0%; transition: width 0.3s; }
        .history-item { display: flex; justify-content: space-between; align-items: center; gap: 1rem; padding: 0.7rem 0; border-bottom: 1px solid var(--border); }
        .history-item:last-child { border-bottom: none; }
        .muted { color: var(--muted); font-size: 0.88rem; }
        .error-callout { background: rgba(239,68,68,0.14); border: 1px solid var(--danger); border-radius: 8px; padding: 0.75rem 0.9rem; margin: 0.65rem 0; color: #fecaca; font-size: 0.88rem; }
        .help-panel { background: #0f172a; border: 1px solid var(--border); border-radius: 10px; padding: 1rem 1.25rem; margin-bottom: 1.5rem; display: none; }
        .help-panel.open { display: block; }
        .toast-stack { position: fixed; bottom: 1.25rem; right: 1.25rem; z-index: 1200; display: flex; flex-direction: column; gap: 0.5rem; max-width: 360px; }
        .toast { background: #1e293b; color: var(--text); border-left: 4px solid var(--accent); padding: 0.75rem 1rem; border-radius: 8px; box-shadow: 0 10px 25px rgba(0,0,0,0.45); display: flex; justify-content: space-between; align-items: center; gap: 0.75rem; font-size: 0.9rem; }
        .toast-success { border-left-color: var(--success); }
        .toast-warning { border-left-color: var(--warning); }
        .toast-error { border-left-color: var(--danger); }
        .toast-close { background: none; border: none; color: var(--muted); cursor: pointer; font-size: 1rem; padding: 0; }
        .modal-backdrop { position: fixed; inset: 0; background: rgba(2,6,23,0.72); z-index: 1100; display: none; align-items: center; justify-content: center; padding: 1rem; }
        .modal-backdrop.open { display: flex; }
        .modal-box { background: var(--card); border: 1px solid var(--border); border-radius: 12px; max-width: 440px; width: 100%; padding: 1.35rem; box-shadow: 0 20px 40px rgba(0,0,0,0.6); }
        .modal-actions { display: flex; justify-content: flex-end; gap: 0.5rem; margin-top: 1.25rem; }
    </style>
</head>
<body>
    <div class="container">
        <div class="header">
            <h1>📀 DVD &amp; Blu-ray Ripper Appliance</h1>
            <div class="header-actions">
                <span class="badge" id="connection-badge">CONNECTING...</span>
                <span class="badge badge-muted" id="appliance-badge">Idle</span>
                <button class="btn btn-secondary btn-sm" type="button" onclick="toggleHelp()">❓ Quick Help</button>
                <a class="btn btn-secondary btn-sm" href="/docs" target="_blank" rel="noopener">📖 API Docs</a>
            </div>
        </div>

        <div class="help-panel" id="help-panel">
            <strong>❓ Quick Reference &amp; Shortcuts</strong>
            <ul class="muted" style="margin: 0.5rem 0 0 1.2rem; padding: 0; line-height: 1.6;">
                <li>Press <code>/</code> anywhere to focus the Title Metadata Search box; press <code>Esc</code> to dismiss modals.</li>
                <li>Workflow: Insert disc &rarr; Match title online &rarr; Click <strong>Select</strong> &rarr; Click <strong>Start Rip</strong>.</li>
                <li>Commercial Blu-ray discs require MakeMKV installed on the appliance host.</li>
                <li>Full REST &amp; SSE specification is available at <a href="/docs" style="color:var(--accent);">/docs</a>.</li>
            </ul>
        </div>

        <div class="card">
            <div style="display: flex; justify-content: space-between; align-items: center; flex-wrap: wrap; gap: 0.5rem; margin-bottom: 1rem;">
                <h2 style="margin:0;">Optical Drive Pool Status</h2>
                <div>
                    <button class="btn btn-secondary btn-sm" type="button" onclick="fetchQueue()">🔄 Refresh Queue</button>
                    <button class="btn btn-secondary btn-sm" type="button" onclick="fetchHistory()">🔄 Refresh History</button>
                </div>
            </div>
            <div id="drives-container">
                <div class="muted">Querying optical drive pool status...</div>
            </div>
            <div style="margin-top: 0.75rem; display: flex; align-items: center; gap: 0.5rem; flex-wrap: wrap;">
                <span class="muted" style="font-size:0.85rem;">Drive Acoustic Profile:</span>
                <button class="btn btn-secondary btn-sm" data-acoustic="silent" type="button" onclick="setAcoustic('silent')">🔇 Silent (4x)</button>
                <button class="btn btn-secondary btn-sm btn-active" data-acoustic="balanced" type="button" onclick="setAcoustic('balanced')">⚖️ Balanced (8x)</button>
                <button class="btn btn-secondary btn-sm" data-acoustic="turbo" type="button" onclick="setAcoustic('turbo')">🚀 Turbo (16x)</button>
            </div>
        </div>

        <div class="card">
            <h2>🔍 Match Title Online (OMDb / IMDb)</h2>
            <div style="display: flex; gap: 0.5rem; margin-bottom: 1rem;">
                <input type="text" id="search-input" class="input" placeholder="Search movie or TV show (press / to focus)..." style="flex: 1;" onkeydown="if(event.key==='Enter') searchImdb()">
                <button class="btn" id="search-btn" type="button" onclick="searchImdb()">🔍 Match Title</button>
            </div>
            <div id="search-results"></div>
        </div>

        <div class="card">
            <div style="display: flex; justify-content: space-between; align-items: center; margin-bottom: 0.75rem;">
                <h2 style="margin:0;">📋 Batch Job Queue</h2>
                <span class="muted" id="queue-count">0 queued</span>
            </div>
            <div id="queue-list" class="muted">Loading queue...</div>
        </div>

        <div class="card">
            <div style="display: flex; justify-content: space-between; align-items: center; flex-wrap: wrap; gap: 0.5rem; margin-bottom: 0.75rem;">
                <h2 style="margin:0;">📜 Ripping History</h2>
                <div style="display: flex; gap: 0.5rem; align-items: center;">
                    <input type="text" id="history-filter" class="input" placeholder="Filter by title, status, or path..." oninput="renderHistoryList()">
                    <button class="btn btn-danger btn-sm" id="clear-history-btn" type="button" onclick="confirmClearHistory()">🗑 Clear History</button>
                </div>
            </div>
            <div id="history-list" class="muted">Loading history...</div>
        </div>
    </div>

    <div class="toast-stack" id="toast-stack" aria-live="polite"></div>

    <div class="modal-backdrop" id="confirm-modal" role="dialog" aria-modal="true" onclick="if(event.target===this) closeConfirmModal()">
        <div class="modal-box">
            <h2 id="confirm-title" style="margin-bottom:0.5rem;">Confirm Action</h2>
            <p id="confirm-body" class="muted" style="margin:0;"></p>
            <div class="modal-actions">
                <button class="btn btn-secondary" type="button" onclick="closeConfirmModal()">Cancel</button>
                <button class="btn btn-danger" id="confirm-ok-btn" type="button">Confirm</button>
            </div>
        </div>
    </div>

    <script>
        let currentPool = [];
        let allHistory = [];
        let activeAcoustic = 'balanced';
        let sseConnected = false;
        let pendingConfirmFn = null;

        function escapeHtml(value) {
            return String(value ?? '')
                .replace(/&/g, '&amp;')
                .replace(/</g, '&lt;')
                .replace(/>/g, '&gt;')
                .replace(/"/g, '&quot;')
                .replace(/'/g, '&#39;');
        }

        function showToast(message, level) {
            const stack = document.getElementById('toast-stack');
            const toast = document.createElement('div');
            toast.className = 'toast toast-' + (level || 'info');
            toast.innerHTML = '<span>' + escapeHtml(message) + '</span><button class="toast-close" type="button" aria-label="Dismiss">&times;</button>';
            toast.querySelector('.toast-close').addEventListener('click', () => toast.remove());
            stack.appendChild(toast);
            setTimeout(() => { if (toast.parentNode) toast.remove(); }, 5000);
        }

        function openConfirmModal(title, body, confirmLabel, onConfirm) {
            document.getElementById('confirm-title').textContent = title;
            document.getElementById('confirm-body').textContent = body;
            const okBtn = document.getElementById('confirm-ok-btn');
            okBtn.textContent = confirmLabel || 'Confirm';
            pendingConfirmFn = onConfirm;
            document.getElementById('confirm-modal').classList.add('open');
        }

        function closeConfirmModal() {
            pendingConfirmFn = null;
            document.getElementById('confirm-modal').classList.remove('open');
        }

        document.getElementById('confirm-ok-btn').addEventListener('click', async () => {
            const fn = pendingConfirmFn;
            closeConfirmModal();
            if (typeof fn === 'function') await fn();
        });

        function toggleHelp() {
            document.getElementById('help-panel').classList.toggle('open');
        }

        function setConnectionState(mode) {
            const badge = document.getElementById('connection-badge');
            badge.className = 'badge';
            if (mode === 'sse') {
                badge.textContent = 'LIVE (SSE)';
            } else if (mode === 'polling') {
                badge.textContent = 'POLLING';
                badge.classList.add('badge-warn');
            } else {
                badge.textContent = 'OFFLINE — Reconnecting...';
                badge.classList.add('badge-danger');
            }
        }

        function highlightAcousticButton(profile) {
            activeAcoustic = profile;
            document.querySelectorAll('button[data-acoustic]').forEach(btn => {
                const active = btn.getAttribute('data-acoustic') === profile;
                btn.classList.toggle('btn-active', active);
            });
        }

        async function postApi(url, body) {
            const opts = { method: 'POST' };
            if (body !== undefined) {
                opts.headers = { 'Content-Type': 'application/json' };
                opts.body = JSON.stringify(body);
            }
            const res = await fetch(url, opts);
            return res.json();
        }

        function renderStatusData(data) {
            const appBadge = document.getElementById('appliance-badge');
            appBadge.textContent = data.status || 'Idle';
            const drives = (data.pool && data.pool.length > 0) ? data.pool : [data];
            currentPool = drives;
            const container = document.getElementById('drives-container');
            container.innerHTML = drives.map(d => {
                const pct = Number(d.progress || 0).toFixed(1);
                const statusLower = String(d.status || '').toLowerCase();
                const isRipping = statusLower.includes('rip');
                const isError = statusLower.includes('error') || statusLower.includes('fail');
                const hasDisc = d.disc && String(d.disc).length > 0;
                const hasSelected = d.has_selected_movie === true;
                const canRip = hasDisc && hasSelected && !isRipping;
                const safeDrive = escapeHtml(d.drive);
                const safeDisc = escapeHtml(d.disc || 'None');
                const safeTitle = escapeHtml(d.current_title || 'None');
                const safeStatus = escapeHtml(d.status || 'Idle');
                let statusDetails = `<strong>Drive:</strong> ${safeDrive} | <strong>Disc:</strong> ${safeDisc} | <strong>Title:</strong> ${safeTitle}`;
                if (d.fps && d.fps !== '0' && d.fps !== 'N/A') {
                    statusDetails += ` | <strong>FPS:</strong> ${escapeHtml(d.fps)} | <strong>Speed:</strong> ${escapeHtml(d.speed)}`;
                }
                const errorHtml = isError
                    ? `<div class="error-callout"><strong>⚠️ Rip Attention Required:</strong> ${safeStatus}. Verify the disc is clean, output storage has free space, and MakeMKV/FFmpeg is configured on the host.</div>`
                    : '';
                const badgeColor = isRipping ? 'var(--accent)' : (isError ? 'var(--danger)' : (d.status === 'Completed' ? 'var(--success)' : '#64748b'));
                const badgeTextColor = isError ? '#fff' : '#000';
                return `
                <div style="background:#0f172a; border:1px solid #334155; border-radius:10px; padding:1.2rem; margin-bottom:1rem;">
                    <div style="display:flex; justify-content:space-between; align-items:center;">
                        <span style="font-weight:bold; font-size:1.05rem; color:var(--accent);">💿 Optical Drive ${safeDrive}</span>
                        <span class="badge" style="background:${badgeColor}; color:${badgeTextColor};">${safeStatus}</span>
                    </div>
                    <div class="muted" style="margin:0.5rem 0;">${statusDetails}</div>
                    ${errorHtml}
                    <div style="display:flex; justify-content:space-between; margin-bottom:0.25rem;">
                        <span class="muted">Progress</span>
                        <span style="font-weight:bold; color:var(--accent);">${pct}%</span>
                    </div>
                    <div class="progress-bar"><div class="progress-fill" style="width:${pct}%"></div></div>
                    <div style="margin-top:0.75rem;">
                        <button class="btn" data-action="rip" data-drive="${safeDrive}" ${canRip ? '' : 'disabled'}>▶ Start Rip</button>
                        <button class="btn btn-danger" data-action="cancel" data-drive="${safeDrive}" ${isRipping ? '' : 'disabled'}>⏹ Cancel</button>
                        <button class="btn btn-secondary" data-action="eject" data-drive="${safeDrive}">⏏ Eject Tray</button>
                    </div>
                </div>`;
            }).join('');
            container.querySelectorAll('button[data-action]').forEach(btn => {
                btn.addEventListener('click', () => {
                    const action = btn.getAttribute('data-action');
                    const drv = btn.getAttribute('data-drive') || '';
                    if (action === 'rip') triggerRip(drv, btn);
                    else if (action === 'cancel') cancelRip(drv);
                    else if (action === 'eject') ejectDisc(drv);
                });
            });
        }

        async function pollStatus() {
            try {
                const res = await fetch('/api/status');
                if (!res.ok) throw new Error('HTTP ' + res.status);
                renderStatusData(await res.json());
                setConnectionState(sseConnected ? 'sse' : 'polling');
            } catch(e) {
                setConnectionState('offline');
            }
        }

        async function searchImdb() {
            const query = document.getElementById('search-input').value.trim();
            if (!query) {
                showToast('Enter a movie or TV show title to search.', 'warning');
                return;
            }
            const btn = document.getElementById('search-btn');
            const container = document.getElementById('search-results');
            btn.disabled = true;
            btn.textContent = '⏳ Searching...';
            container.innerHTML = '<p class="muted">Searching OMDb/IMDb candidates...</p>';
            try {
                const res = await fetch('/api/search?q=' + encodeURIComponent(query));
                const data = await res.json();
                if (!data || data.length === 0) {
                    container.innerHTML = '<p class="muted">No matching titles found.</p>';
                    return;
                }
                container.innerHTML = data.map(item => {
                    const safeId = escapeHtml(item.imdb_id);
                    const safeTitle = escapeHtml(item.title);
                    const safeYear = item.year ? '<span class="muted">(' + escapeHtml(item.year) + ')</span>' : '';
                    const safeType = escapeHtml(item.type_field);
                    const selectBtns = currentPool.length > 1
                        ? currentPool.map(d =>
                            `<button class="btn btn-sm" data-imdb="${safeId}" data-drive="${escapeHtml(d.drive)}">Select for ${escapeHtml(d.drive)}</button>`
                        ).join('')
                        : `<button class="btn btn-sm" data-imdb="${safeId}" data-drive="${escapeHtml(currentPool[0]?.drive || '')}">Select</button>`;
                    return `
                    <div class="history-item">
                        <div>
                            <strong>${safeTitle}</strong> ${safeYear}
                            <div class="muted">IMDb ID: ${safeId} | Type: ${safeType}</div>
                        </div>
                        <div>${selectBtns}</div>
                    </div>`;
                }).join('');
                container.querySelectorAll('button[data-imdb]').forEach(b => {
                    b.addEventListener('click', () => {
                        selectCandidate(b.getAttribute('data-imdb') || '', b.getAttribute('data-drive') || '');
                    });
                });
            } catch(e) {
                container.innerHTML = '<div class="error-callout">Search request failed. Verify network connectivity on the appliance host.</div>';
                showToast('Title search request failed.', 'error');
            } finally {
                btn.disabled = false;
                btn.textContent = '🔍 Match Title';
            }
        }

        async function selectCandidate(imdbId, drive) {
            try {
                const url = '/api/select?imdb_id=' + encodeURIComponent(imdbId) + (drive ? '&drive=' + encodeURIComponent(drive) : '');
                const data = await postApi(url, { imdb_id: imdbId, drive: drive || undefined });
                if (data.success) {
                    showToast('Selected: ' + data.title + (data.year ? ' (' + data.year + ')' : ''), 'success');
                    pollStatus();
                } else {
                    showToast(data.message || 'Title selection failed.', 'error');
                }
            } catch(e) {
                showToast('Error selecting title candidate.', 'error');
            }
        }

        async function fetchQueue() {
            const container = document.getElementById('queue-list');
            const countEl = document.getElementById('queue-count');
            try {
                const res = await fetch('/api/queue/list');
                const jobs = await res.json();
                countEl.textContent = (jobs ? jobs.length : 0) + ' queued';
                if (!jobs || jobs.length === 0) {
                    container.innerHTML = '<p class="muted">No jobs currently queued.</p>';
                    return;
                }
                container.innerHTML = jobs.map(j => `
                    <div class="history-item">
                        <div>
                            <strong>${escapeHtml(j.title)}</strong> <span class="muted">(${escapeHtml(j.media_type)} • ${escapeHtml(j.drive)})</span>
                            <div class="muted">Status: ${escapeHtml(j.status)}</div>
                        </div>
                        <button class="btn btn-danger btn-sm" data-remove-job="${escapeHtml(j.id)}" data-job-title="${escapeHtml(j.title)}">✖ Remove</button>
                    </div>
                `).join('');
                container.querySelectorAll('button[data-remove-job]').forEach(btn => {
                    btn.addEventListener('click', () => {
                        const id = btn.getAttribute('data-remove-job') || '';
                        const title = btn.getAttribute('data-job-title') || 'job';
                        openConfirmModal(
                            'Remove Queued Job',
                            'Remove "' + title + '" from the batch queue?',
                            'Remove Job',
                            async () => {
                                const res = await postApi('/api/queue/remove?id=' + encodeURIComponent(id), { id });
                                showToast(res.message || 'Removed queued job.', res.success === false ? 'error' : 'info');
                                fetchQueue();
                            }
                        );
                    });
                });
            } catch(e) {
                container.innerHTML = '<div class="error-callout">Failed to load job queue.</div>';
            }
        }

        function renderHistoryList() {
            const container = document.getElementById('history-list');
            const filter = (document.getElementById('history-filter').value || '').trim().toLowerCase();
            const filtered = allHistory.filter(item =>
                !filter
                || String(item.title || '').toLowerCase().includes(filter)
                || String(item.status || '').toLowerCase().includes(filter)
                || String(item.output_path || '').toLowerCase().includes(filter)
            );
            document.getElementById('clear-history-btn').disabled = allHistory.length === 0;
            if (allHistory.length === 0) {
                container.innerHTML = '<p class="muted">No ripping history records found.</p>';
                return;
            }
            if (filtered.length === 0) {
                container.innerHTML = '<p class="muted">No history records match your filter.</p>';
                return;
            }
            container.innerHTML = filtered.map(item => `
                <div class="history-item">
                    <div>
                        <strong>${escapeHtml(item.title)}</strong> <span class="muted">(${escapeHtml(item.media_type)})</span>
                        <div class="muted">${escapeHtml(item.output_path)}</div>
                    </div>
                    <div style="text-align:right;">
                        <span style="color:${item.status === 'Success' || item.status === 'Completed' ? '#22c55e' : '#ef4444'}; font-weight:bold;">${escapeHtml(item.status)}</span>
                        <div class="muted">${escapeHtml(item.timestamp)}</div>
                    </div>
                </div>
            `).join('');
        }

        async function fetchHistory() {
            try {
                const res = await fetch('/api/history');
                allHistory = await res.json() || [];
                renderHistoryList();
            } catch(e) {
                document.getElementById('history-list').innerHTML = '<div class="error-callout">Failed to load ripping history.</div>';
            }
        }

        function confirmClearHistory() {
            openConfirmModal(
                'Clear Ripping History',
                'Clear all ' + allHistory.length + ' local ripping history records? Saved video files on disk are never deleted.',
                'Clear History',
                async () => {
                    const data = await postApi('/api/history/clear');
                    showToast(data.message || 'Ripping history cleared.', data.success === false ? 'error' : 'success');
                    fetchHistory();
                }
            );
        }

        function ejectDisc(drive) {
            openConfirmModal(
                'Eject Optical Tray',
                'Eject optical drive tray' + (drive ? ' for ' + drive : '') + '?',
                'Eject Tray',
                async () => {
                    const data = await postApi('/api/eject' + (drive ? '?drive=' + encodeURIComponent(drive) : ''));
                    showToast(data.success ? 'Tray ejected successfully.' : (data.message || 'Failed to eject tray.'), data.success ? 'success' : 'error');
                    pollStatus();
                }
            );
        }

        async function triggerRip(drive, btn) {
            if (btn) { btn.disabled = true; btn.textContent = '⏳ Starting...'; }
            try {
                const data = await postApi('/api/rip' + (drive ? '?drive=' + encodeURIComponent(drive) : ''));
                showToast(data.message || (data.success ? 'Ripping started.' : 'Cannot start rip.'), data.success ? 'success' : 'error');
                if (data.success) pollStatus();
            } catch(e) {
                showToast('Failed to trigger rip job.', 'error');
            } finally {
                if (btn) { btn.disabled = false; btn.textContent = '▶ Start Rip'; }
            }
        }

        function cancelRip(drive) {
            openConfirmModal(
                'Cancel Active Rip',
                'Cancel the active ripping process' + (drive ? ' on drive ' + drive : '') + '? Partial output files will be cleaned up.',
                'Stop Rip',
                async () => {
                    const data = await postApi('/api/cancel' + (drive ? '?drive=' + encodeURIComponent(drive) : ''));
                    showToast(data.message || 'Cancelled active rip.', 'warning');
                    pollStatus();
                }
            );
        }

        async function setAcoustic(profile, drive) {
            try {
                const url = '/api/acoustic?profile=' + encodeURIComponent(profile) + (drive ? '&drive=' + encodeURIComponent(drive) : '');
                const data = await postApi(url);
                highlightAcousticButton(profile);
                showToast(data.message || ('Drive acoustic profile set to ' + profile), 'success');
            } catch(e) {
                showToast('Failed to update acoustic profile.', 'error');
            }
        }

        document.addEventListener('keydown', (e) => {
            if (e.key === 'Escape') {
                closeConfirmModal();
            } else if (e.key === '/' && document.activeElement.tagName !== 'INPUT' && document.activeElement.tagName !== 'TEXTAREA') {
                e.preventDefault();
                document.getElementById('search-input').focus();
            }
        });

        fetchHistory();
        fetchQueue();
        if (!!window.EventSource) {
            const evtSource = new EventSource('/api/events');
            evtSource.onopen = function() {
                sseConnected = true;
                setConnectionState('sse');
            };
            evtSource.onerror = function() {
                sseConnected = false;
                setConnectionState('polling');
            };
            evtSource.onmessage = function(e) {
                try {
                    const data = JSON.parse(e.data);
                    if (data && data.status) {
                        sseConnected = true;
                        setConnectionState('sse');
                        renderStatusData(data);
                    }
                } catch(err) {}
            };
        }
        setInterval(pollStatus, 3000);
        pollStatus();
    </script>
</body>
</html>
"#;

/// Renders a self-contained local OpenAPI 3.0 documentation viewer without unverified third-party CDN scripts.
pub(crate) fn render_swagger_docs_html() -> &'static str {
    r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <title>DVD Ripper REST API Documentation</title>
    <style>
        body { font-family: system-ui, sans-serif; background: #0f172a; color: #f8fafc; margin: 2rem; }
        pre { background: #1e293b; border: 1px solid #334155; border-radius: 8px; padding: 1rem; overflow-x: auto; }
        a { color: #38bdf8; }
    </style>
</head>
<body>
    <h1>DVD Ripper Appliance OpenAPI 3.0 Specification</h1>
    <p>Raw JSON schema: <a href="/api/openapi.json">/api/openapi.json</a></p>
    <pre id="spec">Loading specification...</pre>
    <script>
        fetch('/api/openapi.json').then(r => r.text()).then(t => {
            document.getElementById('spec').textContent = t;
        }).catch(() => {
            document.getElementById('spec').textContent = 'Failed to load /api/openapi.json';
        });
    </script>
</body>
</html>"#
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_embedded_dashboard_and_swagger_html_structure() {
        assert!(EMBEDDED_DASHBOARD_HTML.starts_with("<!DOCTYPE html>"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("function escapeHtml("));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("/api/status"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("/api/events"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("/api/search"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("/api/queue/list"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("/api/history/clear"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("showToast("));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("openConfirmModal("));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("OFFLINE"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("href=\"/docs\""));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("id=\"history-filter\""));
        // Usability Heuristic #3/#8/#9: never use blocking browser alert() or confirm() dialogs
        assert!(!EMBEDDED_DASHBOARD_HTML.contains("alert("));
        assert!(!EMBEDDED_DASHBOARD_HTML.contains("confirm("));

        let docs = render_swagger_docs_html();
        assert!(docs.starts_with("<!DOCTYPE html>"));
        assert!(docs.contains("/api/openapi.json"));
        // Self-contained viewer must not load external CDN scripts
        assert!(!docs.contains("https://"));
        assert!(!docs.contains("http://"));
    }
}
