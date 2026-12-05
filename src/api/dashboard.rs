//! Embedded Web UI dashboard HTML and self-contained OpenAPI documentation viewer.

pub(crate) const EMBEDDED_DASHBOARD_HTML: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>DVD Ripper Embedded Appliance</title>
    <style>
        :root { --bg: #0f172a; --card: #1e293b; --accent: #38bdf8; --text: #f8fafc; --muted: #94a3b8; --success: #22c55e; --danger: #ef4444; }
        body { font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif; background: var(--bg); color: var(--text); margin: 0; padding: 2rem; }
        .container { max-width: 900px; margin: 0 auto; }
        .header { display: flex; align-items: center; justify-content: space-between; border-bottom: 1px solid #334155; padding-bottom: 1rem; margin-bottom: 2rem; }
        h1 { margin: 0; font-size: 1.5rem; color: var(--accent); }
        .badge { background: var(--success); color: #000; font-weight: bold; padding: 0.25rem 0.75rem; border-radius: 9999px; font-size: 0.85rem; }
        .card { background: var(--card); border-radius: 12px; padding: 1.5rem; margin-bottom: 1.5rem; box-shadow: 0 4px 6px -1px rgba(0,0,0,0.3); }
        .btn { background: var(--accent); color: #000; border: none; padding: 0.6rem 1.2rem; border-radius: 8px; font-weight: bold; cursor: pointer; transition: opacity 0.2s; margin-right: 0.5rem; }
        .btn:hover { opacity: 0.9; }
        .btn:disabled { opacity: 0.4; cursor: not-allowed; }
        .btn-danger { background: var(--danger); color: #fff; }
        .btn-secondary { background: #64748b; color: #fff; }
        .progress-bar { width: 100%; background: #334155; height: 12px; border-radius: 6px; overflow: hidden; margin: 1rem 0; }
        .progress-fill { background: var(--accent); height: 100%; width: 0%; transition: width 0.3s; }
        .history-item { display: flex; justify-content: space-between; padding: 0.75rem 0; border-bottom: 1px solid #334155; }
        .history-item:last-child { border-bottom: none; }
        .muted { color: var(--muted); font-size: 0.9rem; }
    </style>
</head>
<body>
    <div class="container">
        <div class="header">
            <h1>📀 DVD Ripper Embedded Appliance</h1>
            <span class="badge" id="appliance-badge">ONLINE</span>
        </div>

        <div class="card">
            <div style="display: flex; justify-content: space-between; align-items: center; margin-bottom: 1rem;">
                <h2 style="margin:0;">Optical Drive Pool Status</h2>
                <button class="btn btn-secondary" style="font-size:0.85rem; padding:0.4rem 0.8rem;" onclick="fetchHistory()">🔄 Refresh History</button>
            </div>
            <div id="drives-container">
                <div class="muted">Querying optical drive pool status...</div>
            </div>
            <div style="margin-top: 0.75rem; display: flex; align-items: center; gap: 0.5rem; flex-wrap: wrap;">
                <span class="muted" style="font-size:0.85rem;">Drive Acoustic Profile:</span>
                <button class="btn btn-secondary" style="padding:0.3rem 0.6rem; font-size:0.8rem;" onclick="setAcoustic('silent')">🔇 Silent (4x)</button>
                <button class="btn btn-secondary" style="padding:0.3rem 0.6rem; font-size:0.8rem;" onclick="setAcoustic('balanced')">⚖️ Balanced (8x)</button>
                <button class="btn btn-secondary" style="padding:0.3rem 0.6rem; font-size:0.8rem;" onclick="setAcoustic('turbo')">🚀 Turbo (16x)</button>
            </div>
        </div>

        <div class="card">
            <h2>🔍 IMDb Metadata Search &amp; Candidate Selection</h2>
            <div style="display: flex; gap: 0.5rem; margin-bottom: 1rem;">
                <input type="text" id="search-input" placeholder="Search title or show name (e.g. Kill Bill, Aliens)..." style="flex: 1; padding: 0.6rem; border-radius: 8px; border: 1px solid #334155; background: #0f172a; color: #fff;" onkeypress="if(event.key==='Enter') searchImdb()">
                <button class="btn" onclick="searchImdb()">🔍 Search IMDb</button>
            </div>
            <div id="search-results"></div>
        </div>

        <div class="card">
            <h2>Ripping History</h2>
            <div id="history-list">Loading history...</div>
        </div>
    </div>

    <script>
        let currentPool = [];

        function escapeHtml(value) {
            return String(value ?? '')
                .replace(/&/g, '&amp;')
                .replace(/</g, '&lt;')
                .replace(/>/g, '&gt;')
                .replace(/"/g, '&quot;')
                .replace(/'/g, '&#39;');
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
            document.getElementById('appliance-badge').innerText = data.status || 'Idle';
            const drives = (data.pool && data.pool.length > 0) ? data.pool : [data];
            currentPool = drives;
            const container = document.getElementById('drives-container');
            container.innerHTML = drives.map(d => {
                const pct = Number(d.progress || 0).toFixed(1);
                const isRipping = d.status && String(d.status).toLowerCase().includes('rip');
                const hasDvd = d.disc && String(d.disc).length > 0;
                const hasSelected = d.has_selected_movie === true;
                const canRip = hasDvd && hasSelected && !isRipping;
                const safeDrive = escapeHtml(d.drive);
                const safeDisc = escapeHtml(d.disc || 'None');
                const safeTitle = escapeHtml(d.current_title || 'None');
                const safeStatus = escapeHtml(d.status);
                let statusDetails = `<strong>Drive:</strong> ${safeDrive} | <strong>Disc:</strong> ${safeDisc} | <strong>Title:</strong> ${safeTitle}`;
                if (d.fps && d.fps !== '0' && d.fps !== 'N/A') {
                    statusDetails += ` | <strong>FPS:</strong> ${escapeHtml(d.fps)} | <strong>Speed:</strong> ${escapeHtml(d.speed)}`;
                }
                return `
                <div style="background:#0f172a; border:1px solid #334155; border-radius:10px; padding:1.2rem; margin-bottom:1rem;">
                    <div style="display:flex; justify-content:space-between; align-items:center;">
                        <span style="font-weight:bold; font-size:1.1rem; color:var(--accent);">💿 Optical Drive ${safeDrive}</span>
                        <span class="badge" style="background:${isRipping ? 'var(--accent)' : (d.status === 'Completed' ? 'var(--success)' : '#64748b')}; color:#000;">${safeStatus}</span>
                    </div>
                    <div class="muted" style="margin:0.5rem 0;">${statusDetails}</div>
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
                    if (action === 'rip') triggerRip(drv);
                    else if (action === 'cancel') cancelRip(drv);
                    else if (action === 'eject') ejectDisc(drv);
                });
            });
        }

        async function pollStatus() {
            try {
                const res = await fetch('/api/status');
                renderStatusData(await res.json());
            } catch(e) {}
        }

        async function searchImdb() {
            const query = document.getElementById('search-input').value.trim();
            if (!query) return;
            const container = document.getElementById('search-results');
            container.innerHTML = '<p class="muted">Searching IMDb/OMDb candidates...</p>';
            try {
                const res = await fetch('/api/search?q=' + encodeURIComponent(query));
                const data = await res.json();
                if (!data || data.length === 0) {
                    container.innerHTML = '<p class="muted">No search results found.</p>';
                    return;
                }
                container.innerHTML = data.map(item => {
                    const safeId = escapeHtml(item.imdb_id);
                    const safeTitle = escapeHtml(item.title);
                    const safeYear = item.year ? '<span class="muted">(' + escapeHtml(item.year) + ')</span>' : '';
                    const safeType = escapeHtml(item.type_field);
                    const selectBtns = currentPool.length > 1
                        ? currentPool.map(d =>
                            `<button class="btn" style="padding: 0.35rem 0.6rem; font-size: 0.8rem; margin-right: 0.3rem;" data-imdb="${safeId}" data-drive="${escapeHtml(d.drive)}">Select for ${escapeHtml(d.drive)}</button>`
                        ).join('')
                        : `<button class="btn" style="padding: 0.35rem 0.8rem; font-size: 0.85rem;" data-imdb="${safeId}" data-drive="${escapeHtml(currentPool[0]?.drive || '')}">Select</button>`;
                    return `
                    <div class="history-item">
                        <div>
                            <strong>${safeTitle}</strong> ${safeYear}
                            <div class="muted">IMDb ID: ${safeId} | Type: ${safeType}</div>
                        </div>
                        <div>${selectBtns}</div>
                    </div>`;
                }).join('');
                container.querySelectorAll('button[data-imdb]').forEach(btn => {
                    btn.addEventListener('click', () => {
                        selectCandidate(btn.getAttribute('data-imdb') || '', btn.getAttribute('data-drive') || '');
                    });
                });
            } catch(e) {
                container.innerHTML = '<p class="muted" style="color:var(--danger)">Search request failed.</p>';
            }
        }

        async function selectCandidate(imdbId, drive) {
            try {
                const url = '/api/select?imdb_id=' + encodeURIComponent(imdbId) + (drive ? '&drive=' + encodeURIComponent(drive) : '');
                const data = await postApi(url, { imdb_id: imdbId, drive: drive || undefined });
                if (data.success) {
                    alert('Selected title: ' + data.title + (data.year ? ' (' + data.year + ')' : '') + (data.drive ? ' for ' + data.drive : ''));
                    pollStatus();
                } else {
                    alert(data.message || 'Selection failed.');
                }
            } catch(e) {
                alert('Error selecting title candidate.');
            }
        }

        async function fetchHistory() {
            try {
                const res = await fetch('/api/history');
                const data = await res.json();
                const container = document.getElementById('history-list');
                if (!data || data.length === 0) {
                    container.innerHTML = '<p class="muted">No ripping history records found.</p>';
                    return;
                }
                container.innerHTML = data.map(item => `
                    <div class="history-item">
                        <div>
                            <strong>${escapeHtml(item.title)}</strong> <span class="muted">(${escapeHtml(item.media_type)})</span>
                            <div class="muted">${escapeHtml(item.output_path)}</div>
                        </div>
                        <div>
                            <span style="color:${item.status === 'Success' || item.status === 'Completed' ? '#22c55e' : '#ef4444'}">${escapeHtml(item.status)}</span>
                            <div class="muted">${escapeHtml(item.timestamp)}</div>
                        </div>
                    </div>
                `).join('');
            } catch(e) {
                document.getElementById('history-list').innerText = 'Failed to load history.';
            }
        }

        async function ejectDisc(drive) {
            if (confirm('Eject optical drive tray' + (drive ? ' for ' + drive : '') + '?')) {
                const data = await postApi('/api/eject' + (drive ? '?drive=' + encodeURIComponent(drive) : ''));
                alert(data.success ? 'Tray ejected successfully.' : 'Failed to eject tray.');
                pollStatus();
            }
        }

        async function triggerRip(drive) {
            const data = await postApi('/api/rip' + (drive ? '?drive=' + encodeURIComponent(drive) : ''));
            alert(!data.success ? ('⚠️ ' + (data.message || 'Cannot start rip.')) : (data.message || 'Triggered rip job.'));
            if (data.success) pollStatus();
        }

        async function cancelRip(drive) {
            if (confirm('Cancel active DVD ripping process' + (drive ? ' on drive ' + drive : '') + '?')) {
                const data = await postApi('/api/cancel' + (drive ? '?drive=' + encodeURIComponent(drive) : ''));
                alert(data.message || 'Cancelled rip job.');
                pollStatus();
            }
        }

        async function setAcoustic(profile, drive) {
            const url = '/api/acoustic?profile=' + encodeURIComponent(profile) + (drive ? '&drive=' + encodeURIComponent(drive) : '');
            const data = await postApi(url);
            alert(data.message || ('Drive acoustic profile set to ' + profile));
        }

        fetchHistory();
        if (!!window.EventSource) {
            const evtSource = new EventSource('/api/events');
            evtSource.onmessage = function(e) {
                try {
                    const data = JSON.parse(e.data);
                    if (data && data.status) {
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

        let docs = render_swagger_docs_html();
        assert!(docs.starts_with("<!DOCTYPE html>"));
        assert!(docs.contains("/api/openapi.json"));
        // Self-contained viewer must not load external CDN scripts
        assert!(!docs.contains("https://"));
        assert!(!docs.contains("http://"));
    }
}
