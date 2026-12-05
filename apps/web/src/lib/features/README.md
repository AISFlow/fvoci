# 기능 폴더

화면은 `features/<기능>/` 아래에 둔다. 바로 아래의 첫 폴더 이름이 기능의 이름이다(`views/kanban`과 `views/table`은 기능 `views`). 기능끼리, 그리고 아래 층에서 기능으로는 가져오지 못한다(ESLint `fvoci/feature-boundaries`); 층 전체는 `src/lib/README.md`.

한 기능이 다른 기능의 것을 써야 할 때 규칙을 풀지 않는다. 여러 기능이 늘 같이 쓰는 것이면 아래 층으로 내리고(계산 `lib/logic`, 상태 `lib/state`, 부품 `lib/components`: 속성 값 부품이 그래서 `lib/components/properties/`에 있다), 한 화면이 다른 화면을 품으면(보드 페이지가 뷰를, 뷰가 카드 상세를 연다) `src/app`에서 조립하며 스니펫이나 인자로 넘긴다.
