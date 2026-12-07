import Foundation
import EventKit
import UserNotifications
import PDFKit
import AppKit
import CoreGraphics

// Shared EventKit store for Calendar and Reminders
private let sharedEventStore = EKEventStore()
private let ekChangeLock = NSLock()
private var ekChangeObserverInstalled = false
private var ekChangeGeneration: UInt64 = 0
private var ekChangeObserverToken: NSObjectProtocol?

@_cdecl("aera_ek_start_change_observer")
public func aera_ek_start_change_observer() -> Bool {
    ekChangeLock.lock()
    defer { ekChangeLock.unlock() }
    if ekChangeObserverInstalled {
        return true
    }
    ekChangeObserverToken = NotificationCenter.default.addObserver(
        forName: .EKEventStoreChanged,
        object: sharedEventStore,
        queue: nil
    ) { _ in
        ekChangeLock.lock()
        ekChangeGeneration &+= 1
        ekChangeLock.unlock()
    }
    ekChangeObserverInstalled = true
    return true
}

@_cdecl("aera_ek_change_generation")
public func aera_ek_change_generation() -> UInt64 {
    ekChangeLock.lock()
    defer { ekChangeLock.unlock() }
    return ekChangeGeneration
}

private let isoFormatter: ISO8601DateFormatter = {
    let f = ISO8601DateFormatter()
    f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    return f
}()

private let isoFallbackFormatter: ISO8601DateFormatter = {
    let f = ISO8601DateFormatter()
    f.formatOptions = [.withInternetDateTime]
    return f
}()

private func parseISO(_ raw: String?) -> Date? {
    guard let s = raw?.trimmingCharacters(in: .whitespacesAndNewlines), !s.isEmpty else {
        return nil
    }
    return isoFormatter.date(from: s) ?? isoFallbackFormatter.date(from: s)
}

private func formatISO(_ date: Date?) -> String? {
    guard let d = date else { return nil }
    return isoFormatter.string(from: d)
}

private func makeCString(_ obj: Any) -> UnsafeMutablePointer<CChar>? {
    guard JSONSerialization.isValidJSONObject(obj),
          let data = try? JSONSerialization.data(withJSONObject: obj, options: []),
          let str = String(data: data, encoding: .utf8) else {
        return strdup("{\"ok\":false,\"error\":\"Failed to encode native bridge response\"}")
    }
    return strdup(str)
}

private func readCString(_ ptr: UnsafePointer<CChar>?) -> String? {
    guard let p = ptr else { return nil }
    return String(cString: p)
}

private func authStatusString(_ status: EKAuthorizationStatus) -> String {
    if #available(macOS 14.0, *) {
        switch status {
        case .fullAccess: return "authorized"
        case .writeOnly: return "write_only"
        case .denied: return "denied"
        case .restricted: return "restricted"
        case .notDetermined: return "not_determined"
        @unknown default: return "unknown"
        }
    } else {
        switch status {
        case .authorized: return "authorized"
        case .denied: return "denied"
        case .restricted: return "restricted"
        case .notDetermined: return "not_determined"
        @unknown default: return "unknown"
        }
    }
}

private func cgColorToHex(_ color: CGColor?) -> String? {
    guard let comps = color?.components, comps.count >= 3 else { return nil }
    let r = Int(max(0, min(255, round(comps[0] * 255))))
    let g = Int(max(0, min(255, round(comps[1] * 255))))
    let b = Int(max(0, min(255, round(comps[2] * 255))))
    return String(format: "#%02x%02x%02x", r, g, b)
}

private func isRunningInAppBundle() -> Bool {
    return Bundle.main.bundleURL.pathExtension.lowercased() == "app"
        && Bundle.main.bundleIdentifier != nil
}

@_cdecl("aera_native_free_string")
public func aera_native_free_string(_ ptr: UnsafeMutablePointer<CChar>?) {
    if let p = ptr {
        free(p)
    }
}

// ============================================================
// APPLE CALENDAR (EventKit)
// ============================================================

@_cdecl("aera_ek_calendar_auth_status")
public func aera_ek_calendar_auth_status() -> UnsafeMutablePointer<CChar>? {
    let status = EKEventStore.authorizationStatus(for: .event)
    return makeCString(["ok": true, "status": authStatusString(status)])
}

@_cdecl("aera_ek_request_calendar_access")
public func aera_ek_request_calendar_access() -> UnsafeMutablePointer<CChar>? {
    let sem = DispatchSemaphore(value: 0)
    var grantedResult = false
    var errorMsg: String? = nil

    if #available(macOS 14.0, *) {
        sharedEventStore.requestFullAccessToEvents { granted, error in
            grantedResult = granted
            errorMsg = error?.localizedDescription
            sem.signal()
        }
    } else {
        sharedEventStore.requestAccess(to: .event) { granted, error in
            grantedResult = granted
            errorMsg = error?.localizedDescription
            sem.signal()
        }
    }

    _ = sem.wait(timeout: .now() + 30)
    let status = authStatusString(EKEventStore.authorizationStatus(for: .event))
    var resp: [String: Any] = ["ok": true, "granted": grantedResult, "status": status]
    if let err = errorMsg { resp["error"] = err }
    return makeCString(resp)
}

@_cdecl("aera_ek_list_calendars")
public func aera_ek_list_calendars() -> UnsafeMutablePointer<CChar>? {
    let status = authStatusString(EKEventStore.authorizationStatus(for: .event))
    guard status == "authorized" else {
        return makeCString(["ok": false, "status": status, "error": "Apple Calendar permission not granted"])
    }
    let cals = sharedEventStore.calendars(for: .event).map { cal -> [String: Any] in
        var item: [String: Any] = [
            "id": cal.calendarIdentifier,
            "title": cal.title,
            "allows_modifications": cal.allowsContentModifications,
            "source_title": cal.source?.title ?? "Apple"
        ]
        if let hex = cgColorToHex(cal.cgColor) {
            item["color"] = hex
        }
        return item
    }
    return makeCString(["ok": true, "calendars": cals])
}

@_cdecl("aera_ek_fetch_events")
public func aera_ek_fetch_events(_ payloadPtr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>? {
    let status = authStatusString(EKEventStore.authorizationStatus(for: .event))
    guard status == "authorized" else {
        return makeCString(["ok": false, "status": status, "error": "Apple Calendar permission not granted"])
    }
    guard let raw = readCString(payloadPtr),
          let data = raw.data(using: .utf8),
          let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
          let startDate = parseISO(json["start_at"] as? String),
          let endDate = parseISO(json["end_at"] as? String) else {
        return makeCString(["ok": false, "error": "Invalid fetch events parameters"])
    }

    let filterIds = Set((json["calendar_ids"] as? [String]) ?? [])
    let allCals = sharedEventStore.calendars(for: .event)
    let selectedCals = filterIds.isEmpty ? allCals : allCals.filter { filterIds.contains($0.calendarIdentifier) }
    if selectedCals.isEmpty {
        return makeCString(["ok": true, "events": []])
    }

    let predicate = sharedEventStore.predicateForEvents(withStart: startDate, end: endDate, calendars: selectedCals)
    let events = sharedEventStore.events(matching: predicate).map { ev -> [String: Any] in
        let baseId = ev.eventIdentifier ?? UUID().uuidString
        // Recurring EventKit instances share the same eventIdentifier across dates;
        // suffix with start timestamp so distinct occurrences never collide as false sync conflicts.
        let uniqueId = ev.hasRecurrenceRules
            ? "\(baseId)::\(Int(ev.startDate.timeIntervalSince1970))"
            : baseId
        var item: [String: Any] = [
            "id": uniqueId,
            "calendar_id": ev.calendar.calendarIdentifier,
            "title": ev.title ?? "Untitled Event",
            "start_at": formatISO(ev.startDate) ?? "",
            "end_at": formatISO(ev.endDate) ?? "",
            "all_day": ev.isAllDay,
            "timezone": ev.timeZone?.identifier ?? TimeZone.current.identifier
        ]
        if let notes = ev.notes { item["description"] = notes }
        if let loc = ev.location { item["location"] = loc }
        if let mod = formatISO(ev.lastModifiedDate) { item["updated_at"] = mod }
        return item
    }
    return makeCString(["ok": true, "events": events])
}

@_cdecl("aera_ek_upsert_event")
public func aera_ek_upsert_event(_ payloadPtr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>? {
    let status = authStatusString(EKEventStore.authorizationStatus(for: .event))
    guard status == "authorized" || status == "write_only" else {
        return makeCString(["ok": false, "error": "Apple Calendar write permission not granted"])
    }
    guard let raw = readCString(payloadPtr),
          let data = raw.data(using: .utf8),
          let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
          let calId = json["calendar_id"] as? String,
          let title = json["title"] as? String,
          let startDate = parseISO(json["start_at"] as? String),
          let endDate = parseISO(json["end_at"] as? String) else {
        return makeCString(["ok": false, "error": "Invalid event payload"])
    }

    guard let calendar = sharedEventStore.calendar(withIdentifier: calId) else {
        return makeCString(["ok": false, "error": "Target Apple Calendar not found"])
    }

    let existingId = json["external_event_id"] as? String
    let event: EKEvent = (existingId.flatMap { sharedEventStore.event(withIdentifier: $0) }) ?? EKEvent(eventStore: sharedEventStore)
    event.calendar = calendar
    event.title = title
    event.notes = json["description"] as? String
    event.location = json["location"] as? String
    event.startDate = startDate
    event.endDate = endDate
    event.isAllDay = (json["all_day"] as? Bool) ?? false
    if let tzId = json["timezone"] as? String, let tz = TimeZone(identifier: tzId) {
        event.timeZone = tz
    }

    do {
        try sharedEventStore.save(event, span: .thisEvent, commit: true)
        return makeCString([
            "ok": true,
            "id": event.eventIdentifier ?? "",
            "updated_at": formatISO(event.lastModifiedDate ?? Date()) ?? ""
        ])
    } catch {
        return makeCString(["ok": false, "error": error.localizedDescription])
    }
}

@_cdecl("aera_ek_delete_event")
public func aera_ek_delete_event(_ eventIdPtr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>? {
    guard let eventId = readCString(eventIdPtr), !eventId.isEmpty else {
        return makeCString(["ok": false, "error": "Event ID is required"])
    }
    guard let event = sharedEventStore.event(withIdentifier: eventId) else {
        return makeCString(["ok": true, "deleted": false])
    }
    do {
        try sharedEventStore.remove(event, span: .thisEvent, commit: true)
        return makeCString(["ok": true, "deleted": true])
    } catch {
        return makeCString(["ok": false, "error": error.localizedDescription])
    }
}

// ============================================================
// APPLE REMINDERS (EventKit)
// ============================================================

@_cdecl("aera_ek_reminders_auth_status")
public func aera_ek_reminders_auth_status() -> UnsafeMutablePointer<CChar>? {
    let status = EKEventStore.authorizationStatus(for: .reminder)
    return makeCString(["ok": true, "status": authStatusString(status)])
}

@_cdecl("aera_ek_request_reminders_access")
public func aera_ek_request_reminders_access() -> UnsafeMutablePointer<CChar>? {
    let sem = DispatchSemaphore(value: 0)
    var grantedResult = false
    var errorMsg: String? = nil

    if #available(macOS 14.0, *) {
        sharedEventStore.requestFullAccessToReminders { granted, error in
            grantedResult = granted
            errorMsg = error?.localizedDescription
            sem.signal()
        }
    } else {
        sharedEventStore.requestAccess(to: .reminder) { granted, error in
            grantedResult = granted
            errorMsg = error?.localizedDescription
            sem.signal()
        }
    }

    _ = sem.wait(timeout: .now() + 30)
    let status = authStatusString(EKEventStore.authorizationStatus(for: .reminder))
    var resp: [String: Any] = ["ok": true, "granted": grantedResult, "status": status]
    if let err = errorMsg { resp["error"] = err }
    return makeCString(resp)
}

@_cdecl("aera_ek_list_reminder_lists")
public func aera_ek_list_reminder_lists() -> UnsafeMutablePointer<CChar>? {
    let status = authStatusString(EKEventStore.authorizationStatus(for: .reminder))
    guard status == "authorized" else {
        return makeCString(["ok": false, "status": status, "error": "Apple Reminders permission not granted"])
    }
    let lists = sharedEventStore.calendars(for: .reminder).map { cal -> [String: Any] in
        var item: [String: Any] = [
            "id": cal.calendarIdentifier,
            "title": cal.title,
            "allows_modifications": cal.allowsContentModifications
        ]
        if let hex = cgColorToHex(cal.cgColor) {
            item["color"] = hex
        }
        return item
    }
    return makeCString(["ok": true, "lists": lists])
}

@_cdecl("aera_ek_fetch_reminders")
public func aera_ek_fetch_reminders(_ payloadPtr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>? {
    let status = authStatusString(EKEventStore.authorizationStatus(for: .reminder))
    guard status == "authorized" else {
        return makeCString(["ok": false, "status": status, "error": "Apple Reminders permission not granted"])
    }

    var filterIds = Set<String>()
    if let raw = readCString(payloadPtr),
       let data = raw.data(using: .utf8),
       let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
       let ids = json["list_ids"] as? [String] {
        filterIds = Set(ids)
    }

    let allLists = sharedEventStore.calendars(for: .reminder)
    let selectedLists = filterIds.isEmpty ? allLists : allLists.filter { filterIds.contains($0.calendarIdentifier) }
    if selectedLists.isEmpty {
        return makeCString(["ok": true, "reminders": []])
    }

    let predicate = sharedEventStore.predicateForReminders(in: selectedLists)
    let sem = DispatchSemaphore(value: 0)
    var fetched: [[String: Any]] = []

    sharedEventStore.fetchReminders(matching: predicate) { reminders in
        if let items = reminders {
            fetched = items.map { rem -> [String: Any] in
                var entry: [String: Any] = [
                    "id": rem.calendarItemIdentifier,
                    "list_id": rem.calendar.calendarIdentifier,
                    "list_name": rem.calendar.title,
                    "title": rem.title ?? "Untitled Reminder",
                    "completed": rem.isCompleted,
                    "priority": rem.priority
                ]
                if let notes = rem.notes { entry["description"] = notes }
                if let comps = rem.dueDateComponents, let date = Calendar.current.date(from: comps), let iso = formatISO(date) {
                    entry["due_at"] = iso
                }
                if let compDate = formatISO(rem.completionDate) {
                    entry["completed_at"] = compDate
                }
                if let mod = formatISO(rem.lastModifiedDate) {
                    entry["updated_at"] = mod
                }
                return entry
            }
        }
        sem.signal()
    }

    _ = sem.wait(timeout: .now() + 15)
    return makeCString(["ok": true, "reminders": fetched])
}

@_cdecl("aera_ek_upsert_reminder")
public func aera_ek_upsert_reminder(_ payloadPtr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>? {
    let status = authStatusString(EKEventStore.authorizationStatus(for: .reminder))
    guard status == "authorized" else {
        return makeCString(["ok": false, "error": "Apple Reminders permission not granted"])
    }
    guard let raw = readCString(payloadPtr),
          let data = raw.data(using: .utf8),
          let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
          let title = json["title"] as? String else {
        return makeCString(["ok": false, "error": "Invalid reminder payload"])
    }

    let targetList: EKCalendar?
    if let listId = json["list_id"] as? String, !listId.isEmpty {
        targetList = sharedEventStore.calendar(withIdentifier: listId)
    } else {
        targetList = sharedEventStore.defaultCalendarForNewReminders()
    }
    guard let calendar = targetList else {
        return makeCString(["ok": false, "error": "No writable Apple Reminders list found"])
    }

    let existingId = json["external_task_id"] as? String
    let reminder: EKReminder = (existingId.flatMap { sharedEventStore.calendarItem(withIdentifier: $0) as? EKReminder }) ?? EKReminder(eventStore: sharedEventStore)
    reminder.calendar = calendar
    reminder.title = title
    reminder.notes = json["description"] as? String
    reminder.isCompleted = (json["completed"] as? Bool) ?? false
    if let p = json["priority"] as? Int {
        reminder.priority = p
    }
    if let dueDate = parseISO(json["due_at"] as? String) {
        reminder.dueDateComponents = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute], from: dueDate)
    }

    do {
        try sharedEventStore.save(reminder, commit: true)
        return makeCString([
            "ok": true,
            "id": reminder.calendarItemIdentifier,
            "updated_at": formatISO(reminder.lastModifiedDate ?? Date()) ?? ""
        ])
    } catch {
        return makeCString(["ok": false, "error": error.localizedDescription])
    }
}

// ============================================================
// NATIVE MACOS NOTIFICATIONS (UserNotifications)
// ============================================================

@_cdecl("aera_un_auth_status")
public func aera_un_auth_status() -> UnsafeMutablePointer<CChar>? {
    guard isRunningInAppBundle() else {
        return makeCString(["ok": true, "status": "unavailable_unbundled"])
    }
    let sem = DispatchSemaphore(value: 0)
    var statusStr = "not_determined"
    UNUserNotificationCenter.current().getNotificationSettings { settings in
        switch settings.authorizationStatus {
        case .authorized: statusStr = "authorized"
        case .provisional: statusStr = "provisional"
        case .denied: statusStr = "denied"
        case .notDetermined: statusStr = "not_determined"
        @unknown default: statusStr = "unknown"
        }
        sem.signal()
    }
    _ = sem.wait(timeout: .now() + 5)
    return makeCString(["ok": true, "status": statusStr])
}

@_cdecl("aera_un_request_auth")
public func aera_un_request_auth() -> UnsafeMutablePointer<CChar>? {
    guard isRunningInAppBundle() else {
        return makeCString(["ok": false, "status": "unavailable_unbundled", "error": "Requires macOS .app bundle"])
    }
    let sem = DispatchSemaphore(value: 0)
    var grantedOut = false
    var errOut: String? = nil
    UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge]) { granted, error in
        grantedOut = granted
        errOut = error?.localizedDescription
        sem.signal()
    }
    _ = sem.wait(timeout: .now() + 15)
    var resp: [String: Any] = ["ok": true, "granted": grantedOut]
    if let err = errOut { resp["error"] = err }
    return makeCString(resp)
}

@_cdecl("aera_un_schedule_notification")
public func aera_un_schedule_notification(_ payloadPtr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>? {
    guard isRunningInAppBundle() else {
        return makeCString(["ok": false, "status": "unavailable_unbundled", "error": "Requires macOS .app bundle"])
    }
    guard let raw = readCString(payloadPtr),
          let data = raw.data(using: .utf8),
          let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
          let identifier = json["identifier"] as? String,
          let title = json["title"] as? String,
          let body = json["body"] as? String else {
        return makeCString(["ok": false, "error": "Invalid notification payload"])
    }

    let content = UNMutableNotificationContent()
    content.title = title
    content.body = body
    content.sound = .default

    let delaySeconds = max(1.0, (json["delay_seconds"] as? Double) ?? 1.0)
    let trigger = UNTimeIntervalNotificationTrigger(timeInterval: delaySeconds, repeats: false)
    let request = UNNotificationRequest(identifier: identifier, content: content, trigger: trigger)

    let sem = DispatchSemaphore(value: 0)
    var errOut: String? = nil
    UNUserNotificationCenter.current().add(request) { error in
        errOut = error?.localizedDescription
        sem.signal()
    }
    _ = sem.wait(timeout: .now() + 5)

    if let err = errOut {
        return makeCString(["ok": false, "error": err])
    }
    return makeCString(["ok": true, "identifier": identifier])
}

@_cdecl("aera_un_cancel_notification")
public func aera_un_cancel_notification(_ idPtr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>? {
    guard isRunningInAppBundle() else {
        return makeCString(["ok": true, "cancelled": false])
    }
    guard let id = readCString(idPtr), !id.isEmpty else {
        return makeCString(["ok": false, "error": "Notification identifier required"])
    }
    let center = UNUserNotificationCenter.current()
    center.removePendingNotificationRequests(withIdentifiers: [id])
    center.removeDeliveredNotifications(withIdentifiers: [id])
    return makeCString(["ok": true, "cancelled": true])
}

// ============================================================
// PDFKIT PAGE RENDERING & VISUAL COLOR SAMPLING
// ============================================================

@_cdecl("aera_pdf_inspect_and_render")
public func aera_pdf_inspect_and_render(_ payloadPtr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>? {
    guard let raw = readCString(payloadPtr),
          let reqData = raw.data(using: .utf8),
          let json = try? JSONSerialization.jsonObject(with: reqData) as? [String: Any] else {
        return makeCString(["ok": false, "error": "Invalid PDF inspect payload"])
    }

    let pdfDoc: PDFDocument?
    if let path = json["pdf_path"] as? String, !path.isEmpty {
        pdfDoc = PDFDocument(url: URL(fileURLWithPath: path))
    } else if let b64 = json["pdf_base64"] as? String,
              let pdfBytes = Data(base64Encoded: b64) {
        pdfDoc = PDFDocument(data: pdfBytes)
    } else {
        return makeCString(["ok": false, "error": "Missing pdf_path or pdf_base64"])
    }

    guard let doc = pdfDoc else {
        return makeCString(["ok": false, "error": "Failed to open PDF with PDFKit"])
    }

    let totalPages = doc.pageCount
    let requestedPages = (json["pages"] as? [Int]) ?? Array(1...min(totalPages, 4))
    let maxDim = CGFloat(max(320, min(2048, (json["max_dimension"] as? Int) ?? 1120)))
    let includePng = (json["include_png"] as? Bool) ?? true

    var renderedList: [[String: Any]] = []
    let colorSpace = CGColorSpaceCreateDeviceRGB()

    for pageNum in requestedPages {
        if pageNum < 1 || pageNum > totalPages { continue }
        guard let page = doc.page(at: pageNum - 1) else { continue }
        let bounds = page.bounds(for: .mediaBox)
        let srcW = max(1.0, bounds.width)
        let srcH = max(1.0, bounds.height)
        let scale = min(maxDim / max(srcW, srcH), 2.0)
        let pxW = max(32, Int(round(srcW * scale)))
        let pxH = max(32, Int(round(srcH * scale)))

        let bytesPerRow = pxW * 4
        var pixelBuf = [UInt8](repeating: 255, count: pxH * bytesPerRow)

        let drewOk: Bool = pixelBuf.withUnsafeMutableBytes { rawBuf in
            guard let baseAddr = rawBuf.baseAddress,
                  let ctx = CGContext(
                    data: baseAddr,
                    width: pxW,
                    height: pxH,
                    bitsPerComponent: 8,
                    bytesPerRow: bytesPerRow,
                    space: colorSpace,
                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
                  ) else {
                return false
            }
            // Fill white paper canvas before drawing PDF operators (standard PDF viewer behavior)
            ctx.setFillColor(red: 1.0, green: 1.0, blue: 1.0, alpha: 1.0)
            ctx.fill(CGRect(x: 0, y: 0, width: CGFloat(pxW), height: CGFloat(pxH)))
            ctx.saveGState()
            ctx.scaleBy(x: CGFloat(pxW) / srcW, y: CGFloat(pxH) / srcH)
            ctx.translateBy(x: -bounds.origin.x, y: -bounds.origin.y)
            page.draw(with: .mediaBox, to: ctx)
            ctx.restoreGState()
            return true
        }

        if !drewOk { continue }

        // Sample a 24x24 grid across the rendered page to detect background & accent colors
        struct ColorBucket {
            var count: Int = 0
            var sumR: Int = 0
            var sumG: Int = 0
            var sumB: Int = 0
        }
        var buckets: [Int: ColorBucket] = [:]
        let stepsX = min(24, pxW)
        let stepsY = min(24, pxH)
        for gy in 0..<stepsY {
            let py = min(pxH - 1, (gy * pxH + pxH / 2) / stepsY)
            for gx in 0..<stepsX {
                let px = min(pxW - 1, (gx * pxW + pxW / 2) / stepsX)
                let idx = py * bytesPerRow + px * 4
                let r = Int(pixelBuf[idx])
                let g = Int(pixelBuf[idx + 1])
                let b = Int(pixelBuf[idx + 2])
                let key = ((r / 12) << 12) | ((g / 12) << 6) | (b / 12)
                var bkt = buckets[key] ?? ColorBucket()
                bkt.count += 1
                bkt.sumR += r
                bkt.sumG += g
                bkt.sumB += b
                buckets[key] = bkt
            }
        }

        let sortedBuckets = buckets.values.sorted { $0.count > $1.count }
        var bgR = 255, bgG = 255, bgB = 255
        if let top = sortedBuckets.first, top.count > 0 {
            bgR = top.sumR / top.count
            bgG = top.sumG / top.count
            bgB = top.sumB / top.count
            // Snap near-pure white (e.g. 253..255) cleanly to #FFFFFF
            if bgR >= 252 && bgG >= 252 && bgB >= 252 {
                bgR = 255; bgG = 255; bgB = 255
            }
        }
        let dominantBgHex = String(format: "#%02X%02X%02X", bgR, bgG, bgB)
        let luminance = (0.2126 * Double(bgR) + 0.7152 * Double(bgG) + 0.0722 * Double(bgB)) / 255.0
        let isLightBg = luminance >= 0.55

        var accents: [String] = []
        var chosenRGB: [(Int, Int, Int)] = [(bgR, bgG, bgB)]
        for bkt in sortedBuckets.dropFirst() {
            if accents.count >= 4 || bkt.count < 2 { break }
            let r = bkt.sumR / bkt.count
            let g = bkt.sumG / bkt.count
            let b = bkt.sumB / bkt.count
            let tooClose = chosenRGB.contains { (cr, cg, cb) in
                let dr = r - cr, dg = g - cg, db = b - cb
                return (dr * dr + dg * dg + db * db) < 1800
            }
            if !tooClose {
                chosenRGB.append((r, g, b))
                accents.append(String(format: "#%02X%02X%02X", r, g, b))
            }
        }

        var pageDict: [String: Any] = [
            "page_number": pageNum,
            "width": pxW,
            "height": pxH,
            "dominant_bg_hex": dominantBgHex,
            "is_light_background": isLightBg,
            "accent_colors": accents
        ]

        if includePng {
            let pngB64: String? = pixelBuf.withUnsafeMutableBytes { rawBuf in
                guard let baseAddr = rawBuf.baseAddress,
                      let ctx = CGContext(
                        data: baseAddr,
                        width: pxW,
                        height: pxH,
                        bitsPerComponent: 8,
                        bytesPerRow: bytesPerRow,
                        space: colorSpace,
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
                      ),
                      let cgImg = ctx.makeImage() else {
                    return nil
                }
                let rep = NSBitmapImageRep(cgImage: cgImg)
                guard let pngData = rep.representation(using: .png, properties: [:]) else {
                    return nil
                }
                return pngData.base64EncodedString()
            }
            if let encoded = pngB64 {
                pageDict["png_base64"] = encoded
            }
        }

        renderedList.append(pageDict)
    }

    return makeCString([
        "ok": true,
        "page_count": totalPages,
        "rendered_pages": renderedList
    ])
}
