/**
 * Korean sample world seeder for `manual-screens.spec.ts` (`FVOCI_SCREENS=1`),
 * building a realistic Korean team workspace (`fvoci 제품팀`) and personal space
 * (`내 공간`) on the in-memory backend for visual layout auditing and the
 * `docs.fvoci.dev` visual user manual.
 */
import type { Page } from '@playwright/test';

import type { DocNode } from '../src/lib/editor/schema.ts';
import type { CalendarDate } from '../src/lib/logic/dates.ts';
import type { BoardViewFields, PropertyTemplate } from '../src/lib/logic/wire.ts';
import type { MemoryBackend } from '../src/lib/state/memory/backend.ts';

export interface SeededManualPlaces {
  sharedWorkspaceId: string;
  personalWorkspaceId: string;
  boardId: string;
  views: {
    kanban: string;
    table: string;
    gallery: string;
    calendar: string;
    gantt: string;
  };
  richCardId: string;
  secondaryBoardId: string;
  secondaryViewId: string;
  blankCardId: string;
  wikiId: string;
  wikiPageId: string;
  sharedCourseId: string;
  personalCourseId: string;
  personalUnitId: string;
  diaryId: string;
  diaryMonthDay: string;
}

interface DevHandle {
  backend: MemoryBackend;
  someoneElse: (index?: number) => MemoryBackend;
}

export async function seedKoreanManualWorld(page: Page): Promise<SeededManualPlaces> {
  return page.evaluate(async () => {
    const pNode = (text: string): DocNode => ({
      type: 'paragraph',
      content: text ? [{ type: 'text', text }] : [],
    });
    const hNode = (level: number, text: string): DocNode => ({
      type: 'heading',
      attrs: { level },
      content: [{ type: 'text', text }],
    });
    const ulNode = (items: readonly string[]): DocNode => ({
      type: 'bulletList',
      content: items.map((item) => ({ type: 'listItem', content: [pNode(item)] })),
    });
    const docOf = (...content: DocNode[]): DocNode => ({ type: 'doc', content });

    const dev = (window as unknown as { fvociDev: DevHandle }).fvociDev;
    const backend = dev.backend;
    backend.latency = 0;

    const workspaces = await backend.workspaces();
    const shared = workspaces.find((ws) => ws.kind !== 'personal') ?? workspaces[0];
    const personal = workspaces.find((ws) => ws.kind === 'personal');
    if (!shared || !personal) throw new Error('missing seeded workspaces');

    backend.world.workspace.title = 'fvoci 제품팀';
    await backend.patchSettings({ timeZone: 'Asia/Seoul' });

    const minjun = dev.someoneElse(0);
    const seoyeon = dev.someoneElse(1);

    // Clear English demo boards/courses/categories so the Korean sidebar is cohesive.
    for (const oldBoard of await backend.boards(shared.id)) {
      await backend.deleteContainer(oldBoard.id);
    }
    for (const oldCourse of await backend.course.courses(shared.id)) {
      await backend.deleteContainer(oldCourse.id);
    }
    for (const cat of await backend.categories(shared.id)) {
      if (cat.type === 'custom') await backend.deleteCategory(shared.id, cat.id);
    }

    const devCat = await backend.createCategory(shared.id, { name: '제품 개발' });
    const docsCat = await backend.createCategory(shared.id, { name: '지식 및 학습' });

    // 1. Korean Roadmap Board with 5 views, hierarchy, rich card, and blank card.
    const cardProperties: PropertyTemplate[] = [
      {
        id: 'prop-status',
        name: '상태',
        type: 'select',
        options: [
          { id: 'opt-todo', label: '할 일', color: 'gray' },
          { id: 'opt-doing', label: '진행 중', color: 'blue' },
          { id: 'opt-review', label: '검토 중', color: 'yellow' },
          { id: 'opt-done', label: '완료', color: 'green' },
        ],
      },
      {
        id: 'prop-priority',
        name: '우선순위',
        type: 'select',
        options: [
          { id: 'prio-urgent', label: '긴급', color: 'red' },
          { id: 'prio-high', label: '높음', color: 'orange' },
          { id: 'prio-normal', label: '보통', color: 'blue' },
        ],
      },
      { id: 'prop-owner', name: '담당자', type: 'person', options: [] },
      { id: 'prop-date', name: '일정', type: 'date', options: [] },
    ];
    const shownProperties = ['prop-status', 'prop-priority', 'prop-owner', 'prop-date'];
    const baseViewFields: Omit<BoardViewFields, 'viewType'> = {
      sort: [],
      shownProperties,
      visibleGroups: ['opt-todo', 'opt-doing', 'opt-review', 'opt-done'],
      hiddenGroups: [],
      collapsedGroups: [],
      filter: { operation: 'and', filters: [] },
      columnWidths: { __title: 280 },
      columnCalculations: {},
      groupCalculations: {},
      defaultTemplateId: '',
    };

    const { board, view: kanbanView } = await backend.createBoard(
      shared.id,
      {
        title: '제품 출시 로드맵',
        description: '4분기 핵심 화면 레이아웃 정리, 실시간 협업 검증 및 정식 배포 일정 보드',
        visibility: 'open',
        cardProperties,
      },
      {
        title: '칸반 보드',
        fields: {
          ...baseViewFields,
          viewType: 'board',
          groupBy: 'prop-status',
          hiddenGroups: [''],
        },
      },
    );
    await backend.patchContainer(board.id, {
      dueDatePropertyId: 'prop-date',
      doneWhen: { kind: 'option', propertyId: 'prop-status', optionIds: ['opt-done'] },
    });
    await backend.addMember(board.id, minjun.userId, 'editor');
    await backend.addMember(board.id, seoyeon.userId, 'commenter');
    await backend.setPublicLink(board.id, { enabled: true });

    const secondaryBoard = await backend.createBoard(
      shared.id,
      { title: '고객 피드백 트래커', visibility: 'open', cardProperties },
      { title: '전체 목록', fields: { ...baseViewFields, viewType: 'table' } },
    );
    const blankCard = await backend.createCard(secondaryBoard.board.id, { title: '' });

    const tableView = await backend.createView(board.id, {
      title: '표 보기',
      fields: { ...baseViewFields, viewType: 'table' },
    });
    const galleryView = await backend.createView(board.id, {
      title: '갤러리',
      fields: { ...baseViewFields, viewType: 'gallery' },
    });
    const calendarView = await backend.createView(board.id, {
      title: '캘린더',
      fields: { ...baseViewFields, viewType: 'calendar', dateProperty: 'prop-date' },
    });
    const ganttView = await backend.createView(board.id, {
      title: '간트 차트',
      fields: {
        ...baseViewFields,
        viewType: 'gantt',
        dateProperty: 'prop-date',
        ganttZoom: 'day',
      },
    });

    const richCard = await backend.createCard(board.id, {
      title: '상단 바 통합 및 빈 섹션 레이아웃 정리',
      properties: {
        'prop-status': 'opt-doing',
        'prop-priority': 'prio-urgent',
        'prop-owner': backend.userId,
        'prop-date': { from: '2026-11-16', to: '2026-11-20' },
      },
      body: docOf(
        hNode(2, '개선 목표'),
        pNode(
          '위키·강좌·일기의 중복 내부 헤더를 제거하고 상단 바 하나로 공유, 휴지통, 관리 메뉴를 통합합니다.',
        ),
        ulNode([
          '좌측 페이지·단원 트리 너비를 288px(w-72)로 넓혀 한글 제목 가독성 확보',
          '새 카드와 단원 하단의 빈 하위카드·첨부·메모 영역을 한 줄 액션 바로 압축',
        ]),
      ),
    });

    await backend.createCard(board.id, {
      title: '강좌·위키·일기 상단 바 도구 레지스트리 구현',
      parentId: richCard.id,
      properties: {
        'prop-status': 'opt-done',
        'prop-priority': 'prio-high',
        'prop-owner': backend.userId,
        'prop-date': { from: '2026-11-16', to: '2026-11-17' },
      },
      body: docOf(pNode('컨테이너 전환 시 도구가 깔끔하게 해제되도록 구성 완료.')),
    });
    await backend.createCard(board.id, {
      title: '한국어 사용 설명서용 스크린샷 자동 캡처 구성',
      parentId: richCard.id,
      properties: {
        'prop-status': 'opt-doing',
        'prop-priority': 'prio-high',
        'prop-owner': minjun.userId,
        'prop-date': { from: '2026-11-18', to: '2026-11-21' },
      },
      body: docOf(pNode('주요 17개 화면을 데스크톱과 모바일 해상도로 자동 촬영합니다.')),
    });

    await backend.createCard(board.id, {
      title: '모바일 드로어 포커스 트랩 및 접근성 점검',
      properties: {
        'prop-status': 'opt-review',
        'prop-priority': 'prio-high',
        'prop-owner': seoyeon.userId,
        'prop-date': { from: '2026-11-15', to: '2026-11-17' },
      },
      body: docOf(pNode('390px 화면에서 상단 더보기 메뉴와 키보드 탐색 순서를 검증합니다.')),
    });
    await backend.createCard(board.id, {
      title: '실시간 아키텍처 문서 검색 색인 최적화',
      properties: {
        'prop-status': 'opt-todo',
        'prop-priority': 'prio-normal',
        'prop-owner': backend.userId,
        'prop-date': { from: '2026-11-18', to: '2026-11-24' },
      },
      body: docOf(pNode('한국어 형태소 및 초성 검색 응답 속도를 측정하고 개선합니다.')),
    });
    await backend.createCard(board.id, {
      title: '초기 온보딩 템플릿 한국어 문구 다듬기',
      properties: {
        'prop-status': 'opt-done',
        'prop-priority': 'prio-normal',
        'prop-owner': minjun.userId,
        'prop-date': { from: '2026-11-11', to: '2026-11-14' },
      },
      body: docOf(pNode('팀 공간과 개인 공간 안내 문구를 자연스러운 한국어로 정리했습니다.')),
    });

    await minjun.createComment(
      board.id,
      richCard.id,
      docOf(pNode('390px 모바일 화면에서도 상단 더보기 메뉴로 깔끔하게 접히는 것 확인했습니다!')),
    );

    // 2. Korean Wiki (`엔지니어링 핸드북`) with nested pages and multi-heading body.
    const wiki = await backend.wiki.createWiki(shared.id, {
      title: '엔지니어링 핸드북',
      description: 'fvoci 아키텍처 설계 원칙, 코드 리뷰 기준, 배포 및 운영 가이드',
      visibility: 'open',
    });
    await backend.addMember(wiki.id, minjun.userId, 'editor');
    const pIntro = await backend.wiki.createPage(wiki.id, {
      title: '팀 온보딩 및 개발 환경',
    });
    await backend.wiki.createPage(wiki.id, {
      title: '로컬 서버와 데이터베이스 실행하기',
      parentId: pIntro.id,
    });
    const pArch = await backend.wiki.createPage(wiki.id, {
      title: '실시간 협업 아키텍처 가이드',
    });
    await backend.wiki.createPage(wiki.id, {
      title: '권한 경계와 조직 데이터 격리 원칙',
      parentId: pArch.id,
    });
    await backend.wiki.createPage(wiki.id, {
      title: '프론트엔드 반응형 레이아웃 규약',
    });
    await backend.wiki.patchPage(wiki.id, pArch.id, {
      readAt: pArch.updatedAt,
      body: docOf(
        hNode(1, '실시간 협업 동기화 구조'),
        pNode(
          'fvoci는 보드·위키·강좌·일기 본문을 Yjs 기반 실시간 룸으로 동기화하며, 서버는 단일 권한 경계 안에서 변경 이력을 안전하게 보관합니다.',
        ),
        hNode(2, '문서 룸 생명주기와 저장 시점'),
        pNode(
          '편집자가 문서를 열면 웹소켓 세션이 룸에 참여하고, 입력이 멈춘 뒤 유휴 시점마다 스냅샷과 버전 이력이 기록됩니다.',
        ),
        hNode(3, '오프라인 재연결 복구'),
        pNode('네트워크가 일시 단절되더라도 로컬 상태 벡터를 비교해 누락된 변경분만 병합합니다.'),
        hNode(2, '워크스페이스 권한 검증'),
        ulNode([
          '공개 컨테이너는 워크스페이스 구성원이 읽기 전용으로 먼저 열람 가능',
          '비공개 컨테이너와 개인 공간 일기는 초대된 구성원 외 접근 원천 차단',
          '외부 공유 링크는 읽기 토큰 범위 안의 블록만 직렬화하여 반환',
        ]),
        hNode(2, '성능 및 메모리 관리 기준'),
        pNode(
          '활성 편집자가 모두 떠난 룸은 마지막 변경 사항을 디스크에 플러시한 뒤 메모리에서 즉시 해제합니다.',
        ),
      ),
    });

    // 3. Shared Workspace Course (`백엔드 시스템 아키텍처 실전`) for Today Hub, Reviews, Meetings & Share Dialog.
    const sharedCourse = await backend.course.createCourse(shared.id, {
      title: '백엔드 시스템 아키텍처 실전',
      description: '분산 트랜잭션, 격리 수준, 실시간 메시징 설계를 다루는 팀 공통 심화 과정',
      visibility: 'open',
    });
    await backend.addMember(sharedCourse.id, minjun.userId, 'editor');
    await backend.addMember(sharedCourse.id, seoyeon.userId, 'viewer');
    await backend.setPublicLink(sharedCourse.id, { enabled: true });

    const scCh1 = await backend.course.createUnit(sharedCourse.id, {
      kind: 'chapter',
      title: '1부. 데이터 일관성과 격리',
    });
    const scU1 = await backend.course.createUnit(sharedCourse.id, {
      kind: 'unit',
      title: '트랜잭션 격리 수준과 잠금 전략',
      parentId: scCh1.id,
      amount: 40,
      amountUnit: 'minutes',
      scheduledDate: '2026-11-16',
    });
    const scU2 = await backend.course.createUnit(sharedCourse.id, {
      kind: 'unit',
      title: '이벤트 기반 아키텍처와 멱등성 설계',
      parentId: scCh1.id,
      amount: 35,
      amountUnit: 'minutes',
      scheduledDate: '2026-11-18',
    });
    await backend.course.putUnitProgress(sharedCourse.id, scU1.id, { completed: true });
    await minjun.course.putUnitProgress(sharedCourse.id, scU1.id, { completed: true });
    await backend.course.reviews.scheduleUnitReview(sharedCourse.id, scU1.id, {
      scheduledDate: '2026-11-18',
      intervalDays: 3,
    });
    await backend.course.meetings.create(sharedCourse.id, {
      title: '주간 아키텍처 코드 리뷰 스터디',
      startsAt: Date.UTC(2026, 10, 18, 8, 0, 0),
      location: '온라인 회의실 B',
      presenterId: backend.userId,
      unitIds: [scU2.id],
    });

    await backend.moveContainerToCategory(shared.id, board.id, devCat.id, 0);
    await backend.moveContainerToCategory(shared.id, secondaryBoard.board.id, devCat.id, 1);
    await backend.moveContainerToCategory(shared.id, wiki.id, docsCat.id, 0);
    await backend.moveContainerToCategory(shared.id, sharedCourse.id, docsCat.id, 1);

    // 4. Personal Space Course (`영어 원서 & 알고리즘 개인 학습`) with long Korean title/desc, schedule, & compact unit header/footer.
    const personalCourse = await backend.course.createCourse(personal.id, {
      title: '영어 원서 & 알고리즘 개인 학습',
      description:
        '매일 원서 1절 정독과 그래프·동적 계획법 핵심 문제 풀이를 꾸준히 병행하는 개인 학습 노트',
      visibility: 'private',
    });
    const pcCh1 = await backend.course.createUnit(personalCourse.id, {
      kind: 'chapter',
      title: '1장. 그래프 탐색과 최단 경로',
    });
    const pcU1 = await backend.course.createUnit(personalCourse.id, {
      kind: 'unit',
      title: '너비 우선 탐색과 위상 정렬 핵심 정리',
      parentId: pcCh1.id,
      amount: 30,
      amountUnit: 'minutes',
    });
    const pcU2 = await backend.course.createUnit(personalCourse.id, {
      kind: 'unit',
      title: '다익스트라와 우선순위 큐 심화 분석',
      parentId: pcCh1.id,
      amount: 45,
      amountUnit: 'minutes',
    });
    const pcU3 = await backend.course.createUnit(personalCourse.id, {
      kind: 'unit',
      title: '벨만-포드와 음수 사이클 판별 연습문제',
      parentId: pcCh1.id,
      amount: 8,
      amountUnit: 'problems',
    });
    const pcCh2 = await backend.course.createUnit(personalCourse.id, {
      kind: 'chapter',
      title: '2장. 영어 기술 원서 강독',
    });
    await backend.course.createUnit(personalCourse.id, {
      kind: 'unit',
      title: 'Designing Data-Intensive Applications 3장 읽기',
      parentId: pcCh2.id,
      amount: 24,
      amountUnit: 'pages',
    });

    await backend.course.putSchedule(personalCourse.id, {
      startDate: '2026-11-14',
      targetDate: '2026-11-21',
      studyDays: 63,
      autoAssign: false,
    });
    // Ensure pcU1 is completed (`2026-11-14`), pcU3 is overdue (`2026-11-16`), and pcU2 is due today (`2026-11-18`) with bookmark.
    await backend.course.patchUnit(personalCourse.id, pcU1.id, { scheduledDate: '2026-11-14' });
    await backend.course.patchUnit(personalCourse.id, pcU3.id, { scheduledDate: '2026-11-16' });
    await backend.course.patchUnit(personalCourse.id, pcU2.id, { scheduledDate: '2026-11-18' });
    await backend.course.putUnitProgress(personalCourse.id, pcU1.id, { completed: true });
    await backend.course.putUnitProgress(personalCourse.id, pcU2.id, {
      completed: false,
      lastPosition: 'p.148 · 3절 연습문제',
    });
    const freshPcU2 = await backend.course.unit(personalCourse.id, pcU2.id);
    await backend.course.patchUnit(personalCourse.id, pcU2.id, {
      readAt: freshPcU2.updatedAt,
      body: docOf(
        hNode(2, '핵심 개념 요약'),
        pNode(
          '간선 가중치가 모두 0 이상일 때 최소 힙 기반 우선순위 큐를 사용하면 O((V + E) log V) 시간 안에 단일 출발점 최단 거리를 구할 수 있습니다.',
        ),
        ulNode([
          '이미 확정된 정점 거리보다 큰 큐 항목은 즉시 건너뛰어 중복 완화 방지',
          '경로 역추적이 필요할 때는 직전 정점 배열을 함께 갱신',
          '원서 148쪽 의사코드와 러스트 BinaryHeap 구현 비교 정리',
        ]),
      ),
    });

    // 5. Personal 3-Year Diary (`일기`) with 3-day streak + 2026 & 2025 entries on `11-18`.
    const diary = await backend.diary.createDiary(personal.id, { title: '일기' });
    const d16 = await backend.diary.createEntry(diary.id, '2026-11-16' as CalendarDate);
    await backend.diary.patchEntry(diary.id, d16.id, {
      mood: 'good',
      weather: '맑음',
      place: '집 서재',
      readAt: d16.updatedAt,
      body: docOf(pNode('주간 목표를 정리하고 그래프 단원 첫 장을 가볍게 완주했다.')),
    });
    const d17 = await backend.diary.createEntry(diary.id, '2026-11-17' as CalendarDate);
    await backend.diary.patchEntry(diary.id, d17.id, {
      mood: 'great',
      weather: '구름 조금',
      place: '판교 오피스',
      readAt: d17.updatedAt,
      body: docOf(pNode('상단 바 통합 설계안을 팀원들과 맞추고 레이아웃 세부 간격을 다듬었다.')),
    });
    const d18 = await backend.diary.createEntry(diary.id, '2026-11-18' as CalendarDate);
    await backend.diary.patchEntry(diary.id, d18.id, {
      mood: 'great',
      weather: '맑고 상쾌함',
      place: '성수동 라운지',
      readAt: d18.updatedAt,
      body: docOf(
        pNode(
          '오전 집중 시간에 다익스트라 단원 노트를 정리하고, 오후에는 한국어 사용 설명서 화면 구성을 점검했다.',
        ),
      ),
    });
    const dPrevYear = await backend.diary.createEntry(diary.id, '2025-11-18' as CalendarDate);
    await backend.diary.patchEntry(diary.id, dPrevYear.id, {
      mood: 'good',
      weather: '선선한 가을바람',
      place: '합정 북카페',
      readAt: dPrevYear.updatedAt,
      body: docOf(
        pNode('작년 오늘에는 첫 문서 편집기 프로토타입을 완성하고 초기 사용자 인터뷰를 준비했다.'),
      ),
    });

    // 6. Personal `My time` (`내 시간`) entries across the week of 2026-11-16..18.
    await backend.time.createTimeEntry({
      kind: 'study',
      workspaceId: personal.id,
      containerId: personalCourse.id,
      blockId: pcU2.id,
      startedAt: Date.UTC(2026, 10, 18, 0, 0, 0),
      endedAt: Date.UTC(2026, 10, 18, 1, 15, 0),
      note: '다익스트라 우선순위 큐 복잡도 증명 및 원서 연습문제 풀이',
    });
    await backend.time.createTimeEntry({
      kind: 'work',
      workspaceId: shared.id,
      containerId: board.id,
      blockId: richCard.id,
      startedAt: Date.UTC(2026, 10, 17, 5, 0, 0),
      endedAt: Date.UTC(2026, 10, 17, 7, 30, 0),
      note: '강좌·위키·일기 상단 바 도구 통합 및 모바일 메뉴 검증',
    });
    await backend.time.createTimeEntry({
      kind: 'lecture',
      workspaceId: shared.id,
      containerId: sharedCourse.id,
      blockId: scU1.id,
      startedAt: Date.UTC(2026, 10, 16, 10, 0, 0),
      endedAt: Date.UTC(2026, 10, 16, 11, 10, 0),
      note: '트랜잭션 격리 수준과 잠금 전략 세미나 수강',
    });

    return {
      sharedWorkspaceId: shared.id,
      personalWorkspaceId: personal.id,
      boardId: board.id,
      views: {
        kanban: kanbanView.id,
        table: tableView.id,
        gallery: galleryView.id,
        calendar: calendarView.id,
        gantt: ganttView.id,
      },
      richCardId: richCard.id,
      secondaryBoardId: secondaryBoard.board.id,
      secondaryViewId: secondaryBoard.view.id,
      blankCardId: blankCard.id,
      wikiId: wiki.id,
      wikiPageId: pArch.id,
      sharedCourseId: sharedCourse.id,
      personalCourseId: personalCourse.id,
      personalUnitId: pcU2.id,
      diaryId: diary.id,
      diaryMonthDay: '11-18',
    };
  });
}
