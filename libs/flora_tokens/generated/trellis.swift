// Generated from design/layout SoT by flora-tokens; do not edit.

public struct FloraTrellisBox: Equatable {
    public let platform: String
    public let surface: String
    public let id: String
    public let kind: String
    public let anchorLeft: Int?
    public let anchorTop: Int?
    public let anchorRight: Int?
    public let anchorBottom: Int?
    public let sizeWidth: Int?
    public let sizeHeight: Int?
    public let gap: Int
    public let repeatAxis: String?
    public let repeatItem: String?
    public let repeatItemH: Int?
    public let repeatGap: Int?
    public let repeatFill: Bool?
    public let nudgeLeft: Int
    public let nudgeTop: Int
    public let nudgeRight: Int
    public let nudgeBottom: Int
    public let cellsLeft: Int?
    public let cellsTop: Int?
    public let cellsRight: Int?
    public let cellsBottom: Int?

    public init(
        platform: String,
        surface: String,
        id: String,
        kind: String,
        anchorLeft: Int?,
        anchorTop: Int?,
        anchorRight: Int?,
        anchorBottom: Int?,
        sizeWidth: Int?,
        sizeHeight: Int?,
        gap: Int,
        repeatAxis: String?,
        repeatItem: String?,
        repeatItemH: Int?,
        repeatGap: Int?,
        repeatFill: Bool?,
        nudgeLeft: Int,
        nudgeTop: Int,
        nudgeRight: Int,
        nudgeBottom: Int,
        cellsLeft: Int?,
        cellsTop: Int?,
        cellsRight: Int?,
        cellsBottom: Int?
    ) {
        self.platform = platform
        self.surface = surface
        self.id = id
        self.kind = kind
        self.anchorLeft = anchorLeft
        self.anchorTop = anchorTop
        self.anchorRight = anchorRight
        self.anchorBottom = anchorBottom
        self.sizeWidth = sizeWidth
        self.sizeHeight = sizeHeight
        self.gap = gap
        self.repeatAxis = repeatAxis
        self.repeatItem = repeatItem
        self.repeatItemH = repeatItemH
        self.repeatGap = repeatGap
        self.repeatFill = repeatFill
        self.nudgeLeft = nudgeLeft
        self.nudgeTop = nudgeTop
        self.nudgeRight = nudgeRight
        self.nudgeBottom = nudgeBottom
        self.cellsLeft = cellsLeft
        self.cellsTop = cellsTop
        self.cellsRight = cellsRight
        self.cellsBottom = cellsBottom
    }
}

public enum FloraTrellis {
    public static let boxes: [FloraTrellisBox] = [
        FloraTrellisBox(platform: "web", surface: "feed", id: "title", kind: "content", anchorLeft: 48, anchorTop: 3, anchorRight: 48, anchorBottom: nil, sizeWidth: nil, sizeHeight: 9, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 3, cellsRight: 335, cellsBottom: 11),
        FloraTrellisBox(platform: "web", surface: "feed", id: "intro", kind: "content", anchorLeft: 48, anchorTop: 15, anchorRight: 48, anchorBottom: nil, sizeWidth: nil, sizeHeight: 5, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 15, cellsRight: 335, cellsBottom: 19),
        FloraTrellisBox(platform: "web", surface: "feed", id: "compose", kind: "content", anchorLeft: 48, anchorTop: 23, anchorRight: 48, anchorBottom: nil, sizeWidth: nil, sizeHeight: 5, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 23, cellsRight: 335, cellsBottom: 27),
        FloraTrellisBox(platform: "web", surface: "feed", id: "list", kind: "container", anchorLeft: 48, anchorTop: 31, anchorRight: 48, anchorBottom: nil, sizeWidth: nil, sizeHeight: 148, gap: 0, repeatAxis: "y", repeatItem: "post", repeatItemH: 28, repeatGap: 2, repeatFill: false, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 31, cellsRight: 335, cellsBottom: 178),
        FloraTrellisBox(platform: "web", surface: "feed", id: "post", kind: "content", anchorLeft: 0, anchorTop: nil, anchorRight: 0, anchorBottom: nil, sizeWidth: nil, sizeHeight: 28, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: nil, cellsTop: nil, cellsRight: nil, cellsBottom: nil),
        FloraTrellisBox(platform: "web", surface: "feed", id: "pagination", kind: "content", anchorLeft: 48, anchorTop: 181, anchorRight: 48, anchorBottom: nil, sizeWidth: nil, sizeHeight: 6, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 181, cellsRight: 335, cellsBottom: 186),
        FloraTrellisBox(platform: "web", surface: "profile_username", id: "avatar", kind: "content", anchorLeft: 48, anchorTop: 3, anchorRight: nil, anchorBottom: nil, sizeWidth: 24, sizeHeight: 12, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 3, cellsRight: 71, cellsBottom: 14),
        FloraTrellisBox(platform: "web", surface: "profile_username", id: "title", kind: "content", anchorLeft: 48, anchorTop: 18, anchorRight: 48, anchorBottom: nil, sizeWidth: nil, sizeHeight: 9, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 18, cellsRight: 335, cellsBottom: 26),
        FloraTrellisBox(platform: "web", surface: "profile_username", id: "handle", kind: "content", anchorLeft: 48, anchorTop: 30, anchorRight: 48, anchorBottom: nil, sizeWidth: nil, sizeHeight: 5, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 30, cellsRight: 335, cellsBottom: 34),
        FloraTrellisBox(platform: "web", surface: "profile_username", id: "bio", kind: "content", anchorLeft: 48, anchorTop: 38, anchorRight: 48, anchorBottom: nil, sizeWidth: nil, sizeHeight: 7, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 38, cellsRight: 335, cellsBottom: 44),
        FloraTrellisBox(platform: "web", surface: "profile_username", id: "posts_heading", kind: "content", anchorLeft: 48, anchorTop: 48, anchorRight: 48, anchorBottom: nil, sizeWidth: nil, sizeHeight: 8, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 48, cellsRight: 335, cellsBottom: 55),
        FloraTrellisBox(platform: "web", surface: "profile_username", id: "list", kind: "container", anchorLeft: 48, anchorTop: 59, anchorRight: 48, anchorBottom: nil, sizeWidth: nil, sizeHeight: 88, gap: 0, repeatAxis: "y", repeatItem: "profile_post", repeatItemH: 16, repeatGap: 2, repeatFill: false, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 59, cellsRight: 335, cellsBottom: 146),
        FloraTrellisBox(platform: "web", surface: "profile_username", id: "profile_post", kind: "content", anchorLeft: 0, anchorTop: nil, anchorRight: 0, anchorBottom: nil, sizeWidth: nil, sizeHeight: 16, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: nil, cellsTop: nil, cellsRight: nil, cellsBottom: nil),
        FloraTrellisBox(platform: "web", surface: "profile_username", id: "back", kind: "content", anchorLeft: 48, anchorTop: 159, anchorRight: 48, anchorBottom: nil, sizeWidth: nil, sizeHeight: 6, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 159, cellsRight: 335, cellsBottom: 164),
        FloraTrellisBox(platform: "web", surface: "rules", id: "title", kind: "content", anchorLeft: 48, anchorTop: 3, anchorRight: 48, anchorBottom: nil, sizeWidth: nil, sizeHeight: 9, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 3, cellsRight: 335, cellsBottom: 11),
        FloraTrellisBox(platform: "web", surface: "rules", id: "intro", kind: "content", anchorLeft: 48, anchorTop: 15, anchorRight: 48, anchorBottom: nil, sizeWidth: nil, sizeHeight: 5, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 15, cellsRight: 335, cellsBottom: 19),
        FloraTrellisBox(platform: "web", surface: "rules", id: "list", kind: "container", anchorLeft: 48, anchorTop: 23, anchorRight: 48, anchorBottom: nil, sizeWidth: nil, sizeHeight: 156, gap: 0, repeatAxis: "y", repeatItem: "rule", repeatItemH: 6, repeatGap: 1, repeatFill: false, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: 48, cellsTop: 23, cellsRight: 335, cellsBottom: 178),
        FloraTrellisBox(platform: "web", surface: "rules", id: "rule", kind: "content", anchorLeft: 0, anchorTop: nil, anchorRight: 0, anchorBottom: nil, sizeWidth: nil, sizeHeight: 6, gap: 0, repeatAxis: nil, repeatItem: nil, repeatItemH: nil, repeatGap: nil, repeatFill: nil, nudgeLeft: 0, nudgeTop: 0, nudgeRight: 0, nudgeBottom: 0, cellsLeft: nil, cellsTop: nil, cellsRight: nil, cellsBottom: nil),
    ]
}
