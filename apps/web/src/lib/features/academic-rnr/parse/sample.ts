/**
 * A decision letter to try the studio with, in two languages as Korean
 * journals take them: the associate editor and the first reviewer in
 * English, the second reviewer in Korean, each reviewer with major and
 * minor comments. The journal, the paper and the people are made up.
 */
export const SAMPLE_LETTER = `Manuscript ID: JAAI-2026-0142
Title: Managerial Overconfidence and Real Earnings Management
Decision: Major Revision

Dear Dr. Kim,

Thank you for submitting your manuscript to the Journal of Applied Accounting Inquiry (a fictional journal). The reviewers and I find the question important, but the paper needs substantial revision before it can be considered further. Please answer each comment below, point by point, with your revision.

Associate Editor's Comments:

1. Both reviewers question the identification strategy. Please explain how the overconfidence measure is kept apart from firm performance, and consider a difference-in-differences design around CEO turnover.
2. The contribution beyond prior work on overconfident CEOs is not yet clear. Please state the incremental contribution in one paragraph of the introduction.

Reviewer 1

Major Comments
1. Endogeneity. The option-based overconfidence measure is likely correlated with past stock returns. Please control for lagged returns and report results with the press-based measure as well.
2. Sample selection. Excluding firms with fewer than five years of data may tilt the sample toward mature firms. Please report a sample attrition table and show that the main results hold in the full sample.
3. The economic magnitude of the main coefficient in Table 4 is hard to read. Please report standardized effects.

Minor Comments
1. Table 2 shows a maximum LEV above 1; please check the winsorization at the 1st and 99th percentiles.
2. There are several typos in Section 3 (e.g., "managment", "discretionay").

심사위원 2

주요 의견
1. 실제 이익조정(REM) 측정치를 산출할 때 쓴 산업-연도별 최소 관측치 기준을 밝혀 주기 바랍니다. 지금 원고에는 이 기준이 없어 결과를 재현하기 어렵습니다.
2. 과신 경영자를 CEO로만 정의한 이유를 설명하고, CFO를 포함한 추가분석을 제시하기 바랍니다.

기타 의견
1. 표 5의 변수 정의를 부록의 변수 정의표와 맞추기 바랍니다.
2. 참고문헌 표기 방식이 투고 규정과 다릅니다. 맞춤법과 띄어쓰기도 다시 확인하기 바랍니다.

Sincerely,
Prof. Jane Doe
Editor-in-Chief
`;
