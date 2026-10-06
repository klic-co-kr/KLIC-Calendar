// Google Tasks 연동 (메인 프로세스 전용)
// - google-calendar.js 의 OAuth 클라이언트(clientFor)를 재사용해 tasks v1 API 호출.
// - 할 일 패널 양방향 동기화 + 캘린더 종일 표시(due)용 정규화.
// - 오류 규약: 네트워크 단절은 throw 로 승격(렌더러가 캐시 보존, OFFLINE_SUPPORT_DESIGN 준수),
//   tasks 권한 없는 기존 토큰(403 insufficient)은 isScopeErr 로 판별 → IPC 가 NEED_RECONSENT 로 정규화.
// 설계 정본: desktop-app/GOOGLE_TASKS_INTEGRATION_DESIGN.md
const { google } = require('googleapis');
const gcal = require('./google-calendar');
const { isNetErr } = require('./net-error');

function _tasksFor(accountId) {
  const client = gcal.clientFor(accountId);
  return client ? google.tasks({ version: 'v1', auth: client }) : null;
}

function _errText(e) {
  return String((e && e.message) || e) + ' ' + (() => { try { return JSON.stringify(e && e.errors); } catch (_) { return ''; } })();
}
/** 기존 refresh token 에 tasks 스코프가 없어 거부된 경우(재동의 필요) 판별. */
function isScopeErr(e) {
  return /insufficient(Permissions|_scope)?|ACCESS_TOKEN_SCOPE_INSUFFICIENT|Request had insufficient authentication scopes/i.test(_errText(e));
}
/**
 * 토큰 자체가 죽은 경우 — refresh token 폐기·만료·사용자가 앱 접근 권한을 회수.
 * ⚠️ 스코프 오류와 «구분»하되 사용자가 할 일은 같다(계정을 다시 연결). 그래서 같은 배너로 안내한다.
 *    이걸 「기타 오류」로 흘리면 계정별 실패가 조용히 스킵되어 «빈 목록 = 성공»으로 돌아간다 —
 *    화면엔 「할 일이 없습니다」가 뜨고 실패 표시도 없다(실제 발생: invalid_grant).
 */
function isAuthErr(e) {
  return /invalid_grant|invalid_token|unauthorized|Token has been expired or revoked/i.test(_errText(e));
}

function normalizeTask(t, tl, accountId) {
  return {
    id: t.id, tasklistId: tl.id, tasklistTitle: tl.title || '할 일', accountId,
    title: t.title || '(제목 없음)', notes: t.notes || '',
    due: t.due ? String(t.due).slice(0, 10) : null,   // due 는 날짜만 유효(시각은 서버가 버림)
    status: t.status === 'completed' ? 'completed' : 'needsAction',
    completedAt: t.completed || null, position: t.position || '', updated: t.updated || null,
    link: t.webViewLink || null,
  };
}

/**
 * 지정 계정의 할 일 목록+할 일 전량 조회(accountId 없으면 첫 계정).
 * @returns {{lists:Array, tasks:Array, needReconsent:string[]}} needReconsent=재동의 필요한 accountId 들
 */
async function listAll(accountId) {
  const all = gcal.listAccounts();
  if (!all.length) throw new Error('NOT_CONNECTED');
  // 할 일은 «지정한 한 계정»에서만 가져온다(TODO_ACCOUNT_SELECTION_DESIGN §1).
  //   필터는 여기 하나뿐이다 — 여러 곳에 흩으면 어긋난다.
  //   ⚠️ 지정한 계정이 «없으면» 빈 결과다. 첫 계정으로 흘리면 사용자가 지정하지 않은 계정을
  //      조회하게 되고, 할 일 범위가 옵트인이 된 뒤로는 권한도 없어 재동의 배너만 뜬다.
  //      인자 자체가 없을 때(하위호환 호출)만 첫 계정을 쓴다.
  const accounts = accountId ? all.filter((a) => a.id === accountId) : [all[0]];
  if (!accounts.length) return { lists: [], tasks: [], needReconsent: [] };
  const lists = [], tasks = [], needReconsent = [];
  let scopeErrAll = null, otherErr = null;
  for (const acc of accounts) {
    const api = _tasksFor(acc.id);
    if (!api) continue;
    let tls = [];
    try {
      let pageToken; let pages = 0;
      do {
        const r = await api.tasklists.list({ maxResults: 100, pageToken });
        (r.data.items || []).forEach((tl) => tls.push(tl));
        pageToken = r.data.nextPageToken; pages += 1;
      } while (pageToken && pages < 100);
    } catch (e) {
      if (isNetErr(e)) throw e;                                  // 네트워크 단절 → 전체 실패(캐시 보존)
      if (isAuthErr(e)) { needReconsent.push(acc.id); scopeErrAll = scopeErrAll === null ? e : scopeErrAll; continue; }
      if (isScopeErr(e)) {
        // 서버가 「권한 없음」이라 답했다 → 그 사실을 남긴다. 안 남기면 발급 시점 scope 만 보고
        //   「권한 있음」으로 알아 동의를 묻지 않고, 스위치는 켜졌는데 아무것도 안 되는 상태가 굳는다.
        try { gcal.markTasksDenied(acc.id, true); } catch (_) {}
        needReconsent.push(acc.id); scopeErrAll = scopeErrAll === null ? e : scopeErrAll; continue;
      }
      otherErr = otherErr || e;                                   // 계정별 기타 실패는 스킵(단, 전부 실패면 위에서 승격)
      continue;
    }
    for (const tl of tls) {
      lists.push({ id: tl.id, title: tl.title || '할 일', accountId: acc.id, updated: tl.updated || null });
      try {
        let pageToken; let pages = 0;
        do {
          const r = await api.tasks.list({ tasklist: tl.id, maxResults: 100, showCompleted: true, showHidden: true, pageToken });
          for (const t of (r.data.items || [])) {
            if (t.deleted) continue;                              // 삭제 마킹 항목 제외
            tasks.push(normalizeTask(t, tl, acc.id));
          }
          pageToken = r.data.nextPageToken; pages += 1;
        } while (pageToken && pages < 200);
      } catch (e) { if (isNetErr(e)) throw e; /* 목록별 실패 스킵(성공 목록은 유지) */ }
    }
  }
  // 전 계정이 재동의 필요 상태면 오류로 승격(IPC 가 NEED_RECONSENT 로 응답)
  if (!lists.length && needReconsent.length && scopeErrAll) throw scopeErrAll;
  // ⚠️ 「하나도 못 읽었는데 오류도 아님」을 만들지 않는다. 계정별 실패를 조용히 스킵하면
  //    빈 결과가 «성공»으로 올라가 화면엔 「할 일이 없습니다」만 뜨고 원인을 알 방법이 없다.
  //    게다가 렌더러가 그것을 「확정적으로 없음」으로 읽어 위젯 미러까지 지운다(§4-B).
  if (!lists.length && otherErr) throw otherErr;
  return { lists, tasks, needReconsent };
}

async function insertTask({ accountId, tasklistId, title, due, status } = {}) {
  const api = _tasksFor(accountId);
  if (!api) throw new Error('NOT_CONNECTED');
  const body = { title: String(title || '').trim() };
  if (!body.title) throw new Error('제목이 비어 있습니다');
  if (due) body.due = due + 'T00:00:00.000Z';
  if (status === 'completed') body.status = 'completed';
  const r = await api.tasks.insert({ tasklist: tasklistId || '@default', requestBody: body });
  return { id: r.data.id };
}

async function patchTask({ accountId, tasklistId, taskId, patch } = {}) {
  const api = _tasksFor(accountId);
  if (!api) throw new Error('NOT_CONNECTED');
  const p = patch || {};
  const body = {};
  if ('title' in p) body.title = p.title;
  if ('notes' in p) body.notes = p.notes;
  if ('due' in p) body.due = p.due ? p.due + 'T00:00:00.000Z' : null;
  if ('status' in p) { body.status = p.status; if (p.status !== 'completed') body.completed = null; } // 완료 해제 시 완료시각 제거
  const r = await api.tasks.patch({ tasklist: tasklistId, task: taskId, requestBody: body });
  return { id: r.data.id, status: r.data.status };
}

async function deleteTask({ accountId, tasklistId, taskId } = {}) {
  const api = _tasksFor(accountId);
  if (!api) throw new Error('NOT_CONNECTED');
  await api.tasks.delete({ tasklist: tasklistId, task: taskId });
  return { ok: true };
}

// ── 목록(tasklist) 관리 ──
// ⚠️ tasklist 리소스에는 «순서» 필드가 없다(task 의 position 과 달리). 구글 API 로 목록 순서를
//    바꿀 방법이 없으므로 패널의 「목록 순서 바꾸기」는 이 앱의 표시 순서로만 저장한다(렌더러).
async function insertList({ accountId, title } = {}) {
  const api = _tasksFor(accountId);
  if (!api) throw new Error('NOT_CONNECTED');
  const t = String(title || '').trim();
  if (!t) throw new Error('목록 이름이 비어 있습니다');
  const r = await api.tasklists.insert({ requestBody: { title: t } });
  return { id: r.data.id, title: r.data.title };
}

async function patchList({ accountId, tasklistId, title } = {}) {
  const api = _tasksFor(accountId);
  if (!api) throw new Error('NOT_CONNECTED');
  const t = String(title || '').trim();
  if (!t) throw new Error('목록 이름이 비어 있습니다');
  const r = await api.tasklists.patch({ tasklist: tasklistId, requestBody: { title: t } });
  return { id: r.data.id, title: r.data.title };
}

module.exports = { listAll, insertTask, patchTask, deleteTask, insertList, patchList, isScopeErr, isAuthErr };
