//! The path and query parameters of the API, as the contract describes them.
//!
//! The handlers read their parameters themselves; these types only say, in a handler's
//! `params(...)`, which ones it reads.

use fvoci_model::{NotificationKind, TimeEntryKind};
use utoipa::openapi::path::{Parameter, ParameterBuilder, ParameterIn};
use utoipa::openapi::schema::{KnownFormat, ObjectBuilder, Schema, SchemaFormat, Type};
use utoipa::openapi::{RefOr, Required};
use utoipa::{IntoParams, PartialSchema};

use crate::app::MAX_PER_PAGE;

/// Defines a type that stands for one parameter.
macro_rules! parameter {
    ($type:ident: $place:ident $name:literal, $schema:ty, $required:ident, $description:literal) => {
        #[doc = $description]
        #[derive(Debug)]
        pub(crate) struct $type;

        impl IntoParams for $type {
            fn into_params(_: impl Fn() -> Option<ParameterIn>) -> Vec<Parameter> {
                vec![
                    ParameterBuilder::new()
                        .name($name)
                        .parameter_in(ParameterIn::$place)
                        .required(Required::$required)
                        .description(Some($description))
                        .schema(Some(<$schema as PartialSchema>::schema()))
                        .build(),
                ]
            }
        }
    };
}

/// The schema of `perPage`: a whole number from 1 to [`MAX_PER_PAGE`].
struct PerPageCount;

impl PartialSchema for PerPageCount {
    fn schema() -> RefOr<Schema> {
        ObjectBuilder::new()
            .schema_type(Type::Integer)
            .format(Some(SchemaFormat::KnownFormat(KnownFormat::Int32)))
            .minimum(Some(1))
            .maximum(Some(MAX_PER_PAGE.get()))
            .into()
    }
}

// -- in the path -----------------------------------------------------------------------

parameter!(WorkspaceId: Path "workspaceId", String, True, "The identifier of the workspace. 404 unless the user of the session works in it, a member who is no guest.");
parameter!(WorkerWorkspaceId: Path "workspaceId", String, True, "The identifier of the workspace. 404 unless the user of the session works in it, a member who is no guest.");
parameter!(PeopleWorkspaceId: Path "workspaceId", String, True, "The identifier of the workspace. 404 unless the user of the session works in it, a member who is no guest; and 404 for the workspace of the user's own space, which has no people to invite, to group, to give another role or to take out.");
parameter!(MemberWorkspaceId: Path "workspaceId", String, True, "The identifier of the workspace. 404 unless the user of the session is a member of it, a guest too.");
parameter!(BoardId: Path "boardId", String, True, "The identifier of the board.");
parameter!(ContainerId: Path "containerId", String, True, "The identifier of the board, the wiki, the diary or the course.");
parameter!(PeopleContainerId: Path "containerId", String, True, "The identifier of the board, the wiki or the course. A diary is 404, as an identifier of nothing is: it is its owner's alone, with nobody to put on it.");
parameter!(LinkedContainerId: Path "containerId", String, True, "The identifier of the board, the wiki or the course. A diary is 404, as an identifier of nothing is.");
parameter!(CopiedContainerId: Path "containerId", String, True, "The identifier of the board, the wiki or the course. A diary is 404, as an identifier of nothing is.");
parameter!(OwnWorkspaceId: Path "workspaceId", String, True, "The identifier of the workspace of the user's own space. 404 for any other workspace, which has no diaries, as for one the user of the session is no member of.");
parameter!(DiaryId: Path "diaryId", String, True, "The identifier of the diary: a board of the `kind` `diary`. A board of another kind is 404, as an identifier of nothing is.");
parameter!(EntryId: Path "entryId", String, True, "The identifier of the entry: an entry of the diary of the path. 404 for an entry of another diary.");
parameter!(CourseId: Path "courseId", String, True, "The identifier of the course: a container of the `kind` `course`. A container of another kind is 404, as an identifier of nothing is.");
parameter!(TripId: Path "tripId", String, True, "The identifier of the trip: a container of the `kind` `trip`. A container of another kind is 404, as an identifier of nothing is.");
parameter!(TripTravelerId: Path "travelerId", String, True, "The identifier of the traveler belonging to the trip of the path.");
parameter!(TripStopId: Path "stopId", String, True, "The identifier of the itinerary stop belonging to the trip of the path.");
parameter!(TripDayDate: Path "dayDate", String, True, "Calendar date (`YYYY-MM-DD`) whose stops will be ripple-shifted.");
parameter!(TripWishlistItemId: Path "itemId", String, True, "The identifier of the Plan B wishlist item belonging to the trip of the path.");
parameter!(TripBookingId: Path "bookingId", String, True, "The identifier of the booking belonging to the trip of the path.");
parameter!(TripExpenseId: Path "expenseId", String, True, "The identifier of the expense belonging to the trip of the path.");
parameter!(TripTaskId: Path "taskId", String, True, "The identifier of the pre-departure task belonging to the trip of the path.");
parameter!(TripPackingItemId: Path "itemId", String, True, "The identifier of the packing item belonging to the trip of the path.");
parameter!(TripContactId: Path "contactId", String, True, "The identifier of the emergency contact belonging to the trip of the path.");
parameter!(MeetingId: Path "meetingId", String, True, "The identifier of the study meeting: a meeting of the course of the path. 404 for one of another course.");
parameter!(ExamId: Path "examId", String, True, "The identifier of the exam: an exam of the course of the path. 404 for one of another course.");
parameter!(UnitId: Path "unitId", String, True, "The identifier of the unit or chapter: a unit or chapter of the course of the path. 404 for one of another course.");
parameter!(ReviewId: Path "reviewId", String, True, "The identifier of the personal review in the course of the path. 404 for another user's review or one of another course.");
parameter!(NoteId: Path "noteId", String, True, "The identifier of the personal note in the course of the path. 404 for another user's note or one of another course.");
parameter!(UnitCommentId: Path "commentId", String, True, "The identifier of the comment: a comment on the unit of the path. 404 for a comment on another unit, and for a block that is no comment.");
parameter!(UnitVersionNumber: Path "version", i64, True, "The number of the version of the unit's body, as `getUnitBodyVersions` lists it.");
parameter!(MonthDayOfYear: Path "monthDay", String, True, "A month and a day without a year, as `11-21`: two digits each. `02-29` is a day of its own, which only leap years have. 400 for anything else.");
parameter!(EntryVersionNumber: Path "version", i64, True, "The number of the version of the entry's body, as `getDiaryEntryBodyVersions` lists it.");
parameter!(BlockId: Path "blockId", String, True, "The identifier of the block.");
parameter!(ReactedContainerId: Path "containerId", String, True, "The identifier of the board, the wiki or the course. A diary is 404, as an identifier of nothing is: its entries are its owner's alone.");
parameter!(ReactedBlockId: Path "blockId", String, True, "The identifier of a comment, a card, a page or a unit of the container of the path. 404 for a block of another container, and for a block of any other type.");
parameter!(ReactionEmoji: Path "emoji", String, True, "The emoji, percent-encoded as any text of a path is (`%F0%9F%91%8D` for 👍): one grapheme of at most 8 code points that has the shape of an emoji, as a pictograph with its variation selector and skin tone, joined to others by zero-width joiners, a flag or a keycap. 400 for any other text.");
parameter!(CardId: Path "cardId", String, True, "The identifier of the card.");
parameter!(FormId: Path "formId", String, True, "The identifier of the intake form: a form of the board of the path. 404 for a form of another board.");
parameter!(FormToken: Path "token", String, True, "The token of the intake form, as `createBoardForm` and `rotateBoardFormToken` answer it.");
parameter!(ViewId: Path "viewId", String, True, "The identifier of the board view.");
parameter!(AttachmentId: Path "attachmentId", String, True, "The identifier of the attachment: an attachment of the card of the path. 404 for an attachment of another card, and for a block that is no attachment.");
parameter!(CardCommentId: Path "commentId", String, True, "The identifier of the comment: a comment on the card of the path. 404 for a comment on another card, and for a block that is no comment.");
parameter!(WikiId: Path "wikiId", String, True, "The identifier of the wiki: a board of the `kind` `wiki`. A board of another kind is 404, as an identifier of nothing is.");
parameter!(PageId: Path "pageId", String, True, "The identifier of the page: a page of the wiki of the path. 404 for a page of another wiki.");
parameter!(CommentId: Path "commentId", String, True, "The identifier of the comment: a comment on the page of the path. 404 for a comment on another page, and for a block that is no comment.");
parameter!(CardNumber: Path "number", i64, True, "The number of the card on the board, as `Card.number` gives it. One that no card of the board has, and what is no number, is 404.");
parameter!(BodyVersionNumber: Path "version", i64, True, "The number of the version of the card's body, as `getCardBodyVersions` lists it.");
parameter!(PageVersionNumber: Path "version", i64, True, "The number of the version of the page's body, as `getPageBodyVersions` lists it.");
parameter!(FileVersionNumber: Path "version", i64, True, "The number of the version of the file, as `getFileVersions` lists it.");
parameter!(FileDiffFromVersion: Path "fromVersion", i64, True, "The base version number of the file to compare from, as `getFileVersions` lists it.");
parameter!(FileDiffToVersion: Path "toVersion", i64, True, "The target version number of the file to compare to, as `getFileVersions` lists it.");
parameter!(LeaseId: Path "leaseId", String, True, "The lease of the file, as `holdFileLease` gave it.");
parameter!(CategoryId: Path "categoryId", String, True, "The identifier of the category, one of the user's own.");
parameter!(TeamId: Path "teamId", String, True, "The identifier of a team within this workspace.");
parameter!(UserId: Path "userId", String, True, "The identifier of the user.");
parameter!(ApiTokenId: Path "tokenId", String, True, "The identifier of the personal API token.");
parameter!(CalendarFeedToken: Path "token", String, True, "The secret subscription token issued by `createCalendarFeed`.");
parameter!(InvitationId: Path "invitationId", String, True, "The identifier of the invitation, as making it and the list answer it. It is not the link's token.");
parameter!(FileId: Path "fileId", String, True, "The identifier of the file, as the upload answered it. It is no UUID: an unguessable name that ends in the file's extension.");
parameter!(FavoriteTargetId: Path "targetId", String, True, "The identifier of what the star is on: a board, a wiki or a course, or a card, a page or a unit of one. A diary and an entry of one are 404, as an identifier of nothing is.");
parameter!(NotificationId: Path "notificationId", String, True, "The identifier of the notification: one of the user of the session.");
parameter!(TimeEntryId: Path "entryId", String, True, "The identifier of the time entry: one of the user of the session.");
parameter!(SubscribedUserId: Path "userId", String, True, "The identifier of the user: the user of the session.");
parameter!(UploadId: Path "uploadId", String, True, "The identifier of the upload, as opening it answered. Only the user who opened it may use it.");
parameter!(PartNumber: Path "partNumber", i64, True, "The number of the part, from 1 to the `partCount` of the upload.");
parameter!(OrgId: Path "orgId", String, True, "The identifier of the organization. 404 unless the user of the session administers it; and 404 for the user's own space, which nobody administers.");
parameter!(MemberOrgId: Path "orgId", String, True, "The identifier of an organization that people work in together. 404 unless the user of the session is a member of it (a guest of its workspaces is none); and 404 for the user's own space, which nobody is a member of.");
parameter!(OrgWorkspaceId: Path "workspaceId", String, True, "The identifier of a workspace of the organization. 404 for one of no other organization.");

// -- in the headers --------------------------------------------------------------------

parameter!(AcceptLanguage: Header "Accept-Language", String, False, "The languages the reader takes, as RFC 9110 writes them (`ko-KR, ko;q=0.9, en;q=0.8`). Read where the user's settings name no language the server writes in: the range of the highest `q` that names English or Korean decides, the first of them for equal `q`, and `*` is English.");
parameter!(DeviceTimeZone: Header "X-Fvoci-Time-Zone", String, False, "The IANA name of the time zone of the device the request comes from (`Asia/Seoul`), as the browser says it. Read where the user's settings leave their time zone to the device (`auto`): the days a welcome board or a copy of a built-in template is moved to, and the day a course schedule, the learning of today, the Today hub and a learner's reviews count as today, are the days it is in that zone, and in UTC where the header is left out. A name that is no zone of the server's database is ignored, and the request goes on.");
parameter!(SnapshotIfNoneMatch: Header "If-None-Match", String, False, "The `ETag` of the snapshot the client keeps, as an answer of this operation told it to the same user: where the snapshot reads the same now, it is answered 304 with no body, and the client shows the one it keeps. A list of tags is compared with each, and `W/` before one is not looked at.");
parameter!(ContentDigest: Header "Content-Digest", String, True, "The SHA-256 digest of the part, as RFC 9530 writes it: `sha-256=:<base64 of the 32 bytes>:`. Other algorithms in the header are not looked at.");

// -- in the query ----------------------------------------------------------------------

parameter!(LoginOrg: Query "org", String, False, "The identifier of the organization the login page is for. A user's own space has no login page: its identifier is that of no organization here.");
parameter!(StartOrg: Query "org", String, True, "The identifier of the organization whose provider the person signs in through. A user's own space has no provider.");
parameter!(CallbackOrg: Path "orgId", String, True, "The organization the sign-in was started for: each has an address of its own to come back to (its provider's `redirectUri`).");
parameter!(OidcIssuer: Query "iss", String, False, "The issuer that answered (RFC 9207), if the provider says: it must be the provider's.");
parameter!(OidcState: Query "state", String, False, "The `state` the sign-in was started with, as the provider sends it back.");
parameter!(OidcCode: Query "code", String, False, "The authorization code the provider gives.");
parameter!(OidcError: Query "error", String, False, "The provider's code of why it did not let the person sign in.");
parameter!(SharedReadToken: Query "readToken", String, True, "The read token of the board, as `getPublicLink` answers it while the board's public link is enabled.");
parameter!(DisableNotify: Query "disableNotify", bool, False, "`true` keeps the change from being told to anybody: the people it newly mentions, or gives a card to, get no notification of it.");
parameter!(BodyFormat: Query "format", String, False, "`markdown` gives the body in Markdown (`bodyMarkdown`, with `hasComplexBlocks` and `complexBlocks`) in place of `body`; `json`, or left out, gives `body`. Any other value is refused (400).");
parameter!(CardText: Query "q", String, False, "Only the cards whose title holds this text, whatever the case of its letters; `#12` the card of that number.");
parameter!(CardParent: Query "parentId", String, False, "`root` gives only the top-level cards, a card's identifier only the cards right below it.");
parameter!(CardAssignee: Query "assigneeId", String, False, "Only the cards a property that gives them to people (`person`, `multiPerson`) gives to this user; `me` is the caller.");
parameter!(CardPropertyId: Query "propertyId", String, False, "With `propertyValue`: only the cards whose value of this property is that value, or holds it among its values (an option of a `select` or `multiSelect`, a user of a `person` or `multiPerson`).");
parameter!(CardPropertyValue: Query "propertyValue", String, False, "The value `propertyId` asks for; sent only with it.");
parameter!(UpdatedSince: Query "updatedSince", i64, False, "Only the cards changed at or after this time (`updatedAt`), in milliseconds since the Unix epoch. What is typed in a card's body reaches its `updatedAt` up to ten seconds later: ask again from the last `updatedAt` seen minus ten seconds.");
parameter!(CardSort: Query "sort", String, False, "The order: `created_asc` (the oldest first, as without it), `updated_desc` (the last changed first) or `number_asc` (by number, templates last). Any other value is refused (400).");
parameter!(Compact: Query "compact", bool, False, "`true` gives each card in short (`CompactCard`). Any other value does not.");
parameter!(GraphKindsFilter: Query "kinds", String, False, "The kinds of node the graph shows, separated by commas: `board`, `card`, `wiki`, `page`, `course` and `unit`. Left out or empty, every kind. Any other word is refused (400).");
parameter!(GraphCenter: Query "containerId", String, False, "Centers the graph on this board, wiki or course: what is on it, and what links with that. 404 unless it is one of the workspace the user reads, of the kinds asked for: a diary, a container in the trash or of another workspace, one the user does not read and an identifier of nothing are answered alike.");
parameter!(GraphLimit: Query "limit", i64, False, "The most nodes the graph has, from 1 to 500; left out, 250. Any other value is refused (400).");
parameter!(ContainerKindFilter: Query "kind", String, False, "Only the containers of this kind: `board`, `wiki`, `course`, `trip` or `diary` (a personal API token reaches no diary).");
parameter!(ContainerVisibilityFilter: Query "visibility", String, False, "Only the containers of this visibility: `open` or `private`.");
parameter!(ContainerText: Query "q", String, False, "Only the containers whose title holds this text, whatever the case of its letters.");
parameter!(JoinedOnly: Query "joinedOnly", bool, False, "`true` gives only the containers the caller is a member of, not the open ones they are not.");
parameter!(Preview: Query "preview", bool, False, "`true` gives each card its `preview`. Any other value does not, and the cards have none.");
parameter!(AsTemplate: Query "asTemplate", bool, False, "`true` makes the copy a template. Any other value does not.");
parameter!(ToWorkspace: Query "toWorkspace", String, False, "The workspace the copy goes to: one the user works in. Left out, the workspace of the path.");
parameter!(OneBlockId: Query "blockId", String, False, "Asks for the one block with this identifier, in a list of one, and the other parameters are not looked at. 404 if the board has no such block.");
parameter!(ParentId: Query "parentId", String, False, "Asks for the blocks right below the block of this identifier, of the `type` `comment` or `attachment` (any other type, or none, is 400), a page at a time (`page`, `perPage`). A card's sub-cards come from `getSharedCards`, and each one with its body by `blockId`.");
parameter!(BlockTypeFilter: Query "type", String, False, "The type of the blocks asked for, written as the blocks have it: `comment` or `attachment` with `parentId`, `view` without it (the board's views, whole). Anything else is 400.");
parameter!(UnreadOnly: Query "unread", bool, False, "`true` lists only the notifications not read; `false`, or left out, every one. Anything else is 400.");
parameter!(NotificationKindOnly: Query "kind", NotificationKind, False, "Lists only the notifications of this kind (`mention`, `assignment`, ...), and of them only those whose `subject` the user reads now: one that says nothing says no kind either, and a page may hold fewer than `perPage` while more follow. Left out, every kind. Anything else is 400.");
parameter!(ArchivedOnly: Query "archived", bool, False, "`true` lists the notifications put away (`archiveNotification`) in place of those of the inbox; `false`, or left out, the inbox. Anything else is 400.");
parameter!(ReadThrough: Query "through", i64, False, "The time, in milliseconds, up to which the notifications are read: those whose latest happened later (`updatedAt`) stay unread. Left out, now.");
parameter!(Page: Query "page", u32, False, "The page, counted from 0. Left out, the first one. Below 0 or above 2147483647 is 400.");
parameter!(PerPage: Query "perPage", PerPageCount, False, "How many a page has, from 1 to 1000. Left out, 50. Anything else is 400: a longer list is read page after page.");
parameter!(SearchTerm: Query "q", String, False, "What to look for. Without it nothing is found.");
parameter!(TitleTerm: Query "q", String, False, "The words to look for in titles, at most 200 characters. Without it, what was changed last is found.");
parameter!(SearchField: Query "field", String, False, "What the term is matched against: `title` (also when left out), or `property_name`, for the boards whose own `properties` object has a member named exactly as the term. Anything else is 400.");
parameter!(ContentText: Query "q", String, False, "The words to find, or `#12` (`#00012` normalized to `12`) to match cards by their number across readable boards, at most 200 characters. Without it nothing is found.");
parameter!(ContentKind: Query "kind", String, False, "The kind of thing to find: `card`, `page`, `entry`, `unit` or `trip`. Left out, every kind. Anything else is 400.");
parameter!(DaysFrom: Query "from", String, True, "The first day to list, as `2026-11-01`. 400 for what is no day, and where it is left out.");
parameter!(DaysTo: Query "to", String, True, "The last day to list, as `2026-11-30`, at most 365 days after the first. 400 for what is no day, and where it is left out.");
parameter!(ContentLimit: Query "limit", i64, False, "How many hits to answer with at most, from 1 to 50; 20 if left out.");
parameter!(ReviewStatus: Query "status", String, False, "Filter course reviews by completion state: `pending`, `completed`, or `all` (also when left out). Anything else is 400.");
parameter!(ReviewUnitId: Query "unitId", String, False, "Narrows the course review list to reviews for this unit.");
parameter!(NoteKind: Query "kind", String, False, "Filter unit notes by category: `question`, `mistake`, or `review`. Left out, every category. Anything else is 400.");
parameter!(UserSearch: Query "search", String, False, "Narrows the list to users whose name has this text in it. In the text `%` stands for any text and `_` for any one character. Whether the case of letters counts depends on the database the server runs on.");
parameter!(TimeFrom: Query "from", i64, False, "Inclusive start of the window, in milliseconds since the Unix epoch: the entries that started in it, ran into it (`endedAt > from`) or, running, have run into it by now are listed, and `summary` counts only their time from `from` on.");
parameter!(TimeTo: Query "to", i64, False, "Inclusive end of the window, in milliseconds since the Unix epoch: the entries that started by `to` are listed, and `summary` counts only their time up to `to`. Must be greater than or equal to `from` when both are given.");
parameter!(TimeKind: Query "kind", TimeEntryKind, False, "Narrows the list to entries of this kind: `lecture`, `study`, `work` or `other`. Anything else is 400.");
parameter!(TimeBlockId: Query "blockId", String, False, "Narrows the list to entries linked to this card or unit identifier.");
parameter!(TimeContainerId: Query "containerId", String, False, "Narrows the list to entries linked to this board or course identifier.");
parameter!(OperatorUserId: Path "userId", String, True, "The identifier of the target data subject account or pending registration.");
parameter!(OperatorOrgId: Path "orgId", String, True, "The identifier of a live shared organization. Personal spaces are 404.");
parameter!(MailSuppressionId: Path "suppressionId", String, True, "The identifier of a suppression on the list of addresses outgoing mail is not sent to.");
parameter!(OperatorRegisterLimit: Query "limit", u32, False, "Maximum register entries per page (1-200, default 50).");
parameter!(OperatorRegisterBefore: Query "before", String, False, "Exclusive cursor entry identifier from `nextBefore` of the previous page.");
parameter!(MailSuppressionBefore: Query "before", String, False, "Exclusive cursor from `nextBefore` of the previous page, as it was answered. It names a place in the list, not a suppression, so it still reads on after that suppression is lifted. Anything else is 400.");
parameter!(OperatorUninspectedOnly: Query "uninspectedOnly", bool, False, "`true` lists only `operator_audit_log` entries awaiting monthly inspection (`inspectedAt` is absent).");
parameter!(TripStaticMapDay: Query "day", String, False, "Optional calendar date (`YYYY-MM-DD`) to restrict rendered markers and polylines to a single day.");
parameter!(TripStaticMapWidth: Query "width", u16, False, "Image width in pixels (64-640, default 640).");
parameter!(TripStaticMapHeight: Query "height", u16, False, "Image height in pixels (64-640, default 360).");
