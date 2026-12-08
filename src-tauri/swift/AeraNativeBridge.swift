import Foundation
import EventKit
import UserNotifications
import PDFKit
import AppKit
import CoreGraphics
import QuartzCore
import AVFoundation
import Speech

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

// MARK: - Floating Bar NSWindow Configuration (macOS Always-On-Top Across All Spaces)

// MARK: - True macOS NSPanel for Spotlight-Style Full-Screen Floating Bar

private final class AeraFloatingPanel: NSPanel {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    override func cancelOperation(_ sender: Any?) {
        AeraFloatingPanelController.shared.handleEscapePressed()
    }
}

private final class AeraFloatingPanelController: NSObject, NSWindowDelegate, @unchecked Sendable {
    static let shared = AeraFloatingPanelController()

    private var panel: AeraFloatingPanel?
    private var blurGeneration: UInt64 = 0
    private var escapeGeneration: UInt64 = 0
    private var hideToken: UInt64 = 0
    private var currentAnchor: String = "text"
    private var customMinimizedOrigin: NSPoint? = nil
    private var customExpandedBottomCenter: NSPoint? = nil
    private let lock = NSLock()

    func attachWebviewWindow(_ tauriWindow: NSWindow) {
        if panel != nil {
            tauriWindow.orderOut(nil)
            return
        }
        guard let contentView = tauriWindow.contentView else { return }

        let p = AeraFloatingPanel(
            contentRect: NSRect(x: 0, y: 0, width: 640, height: 136),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        p.level = NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.mainMenuWindow)) + 2)
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        p.isFloatingPanel = true
        p.becomesKeyOnlyIfNeeded = false
        p.hidesOnDeactivate = false
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = false
        p.isMovableByWindowBackground = false
        p.delegate = self

        // Transfer the live Tauri WKWebView hierarchy into our real NSPanel,
        // leaving a non-nil placeholder NSView on tauriWindow so `tao` never panics on contentView().unwrap()!
        tauriWindow.contentView = NSView(frame: NSRect(x: 0, y: 0, width: 1, height: 1))
        contentView.frame = NSRect(x: 0, y: 0, width: 640, height: 136)
        contentView.autoresizingMask = [.width, .height]
        p.contentView = contentView
        tauriWindow.orderOut(nil)

        panel = p
    }

    func showAndPosition(anchor: String, width: Double, height: Double, shouldFocus: Bool) -> Bool {
        guard let p = panel else { return false }
        currentAnchor = anchor

        let referencePt: NSPoint
        if anchor == "minimized", let saved = customMinimizedOrigin {
            referencePt = saved
        } else if anchor != "minimized", let savedCenter = customExpandedBottomCenter {
            referencePt = savedCenter
        } else {
            referencePt = NSEvent.mouseLocation
        }

        let screen = NSScreen.screens.first { NSMouseInRect(referencePt, $0.frame, false) }
            ?? NSScreen.screens.first { NSMouseInRect(NSEvent.mouseLocation, $0.frame, false) }
            ?? NSScreen.main
            ?? NSScreen.screens.first
        let sf = screen?.frame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)

        let w = max(280.0, min(width, sf.width - 40.0))
        let h = max(76.0, min(height, sf.height - 110.0))

        let x: Double
        let y: Double
        if anchor == "minimized" {
            if let saved = customMinimizedOrigin {
                x = max(sf.minX + 8.0, min(saved.x, sf.maxX - w - 8.0))
                y = max(sf.minY + 8.0, min(saved.y, sf.maxY - h - 8.0))
            } else {
                x = sf.maxX - w - 20.0
                y = sf.minY + 24.0
            }
        } else {
            if let savedCenter = customExpandedBottomCenter {
                x = max(sf.minX + 8.0, min(savedCenter.x - w / 2.0, sf.maxX - w - 8.0))
                y = max(sf.minY + 8.0, min(savedCenter.y, sf.maxY - h - 8.0))
            } else {
                // Bottom-Center Dock Style: bottom edge anchored 78pt above screen bottom; grows upward!
                x = sf.minX + (sf.width - w) / 2.0
                y = sf.minY + 78.0
            }
        }

        p.level = NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.mainMenuWindow)) + 2)
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]

        hideToken &+= 1
        let targetFrame = NSRect(x: x, y: y, width: w, height: h)
        let wasVisible = p.isVisible && p.alphaValue > 0.05

        if !wasVisible {
            let startFrame = NSRect(x: x, y: y - 14.0, width: w, height: h)
            p.alphaValue = 0.0
            p.setFrame(startFrame, display: false)
            p.orderFrontRegardless()
            NSAnimationContext.runAnimationGroup { ctx in
                ctx.duration = 0.24
                ctx.timingFunction = CAMediaTimingFunction(controlPoints: 0.16, 1.0, 0.3, 1.0)
                ctx.allowsImplicitAnimation = true
                p.animator().alphaValue = 1.0
                p.animator().setFrame(targetFrame, display: true)
            }
        } else {
            let cur = p.frame
            let moved = abs(cur.origin.x - targetFrame.origin.x) > 0.5
                || abs(cur.origin.y - targetFrame.origin.y) > 0.5
                || abs(cur.size.width - targetFrame.size.width) > 0.5
                || abs(cur.size.height - targetFrame.size.height) > 0.5
            p.orderFrontRegardless()
            if moved || p.alphaValue < 0.99 {
                NSAnimationContext.runAnimationGroup { ctx in
                    ctx.duration = 0.22
                    ctx.timingFunction = CAMediaTimingFunction(controlPoints: 0.22, 1.0, 0.36, 1.0)
                    ctx.allowsImplicitAnimation = true
                    p.animator().alphaValue = 1.0
                    p.animator().setFrame(targetFrame, display: true)
                }
            }
        }

        if shouldFocus {
            p.makeKeyAndOrderFront(nil)
            // Make WKWebView first responder so typing works immediately over Full-Screen apps without Space switch!
            if let cv = p.contentView {
                p.makeFirstResponder(cv)
            }
        }
        return true
    }

    func startDrag() {
        guard let p = panel else { return }
        guard (NSEvent.pressedMouseButtons & 1) != 0 else { return }

        let dragEvent: NSEvent?
        if let cur = NSApp.currentEvent, cur.type == .leftMouseDown, cur.window === p {
            dragEvent = cur
        } else {
            let screenPt = NSEvent.mouseLocation
            let winPt = p.convertPoint(fromScreen: screenPt)
            dragEvent = NSEvent.mouseEvent(
                with: .leftMouseDown,
                location: winPt,
                modifierFlags: [],
                timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: p.windowNumber,
                context: nil,
                eventNumber: 0,
                clickCount: 1,
                pressure: 1.0
            )
        }
        guard let event = dragEvent else { return }
        p.performDrag(with: event)

        let f = p.frame
        if currentAnchor == "minimized" {
            customMinimizedOrigin = NSPoint(x: f.origin.x, y: f.origin.y)
        } else {
            customExpandedBottomCenter = NSPoint(x: f.midX, y: f.origin.y)
        }
    }

    func hide() {
        guard let p = panel, p.isVisible else { return }
        hideToken &+= 1
        let myToken = hideToken
        let startFrame = p.frame
        let endFrame = NSRect(
            x: startFrame.origin.x,
            y: startFrame.origin.y - 12.0,
            width: startFrame.size.width,
            height: startFrame.size.height
        )
        NSAnimationContext.runAnimationGroup({ ctx in
            ctx.duration = 0.19
            ctx.timingFunction = CAMediaTimingFunction(controlPoints: 0.4, 0.0, 0.2, 1.0)
            ctx.allowsImplicitAnimation = true
            p.animator().alphaValue = 0.0
            p.animator().setFrame(endFrame, display: true)
        }, completionHandler: { [weak self] in
            DispatchQueue.main.async {
                guard let self = self, self.hideToken == myToken else { return }
                p.orderOut(nil)
                p.alphaValue = 1.0
                p.setFrame(startFrame, display: false)
            }
        })
    }

    func handleEscapePressed() {
        lock.lock()
        escapeGeneration &+= 1
        lock.unlock()
        hide()
    }

    func currentBlurGeneration() -> UInt64 {
        lock.lock()
        defer { lock.unlock() }
        return blurGeneration
    }

    func currentEscapeGeneration() -> UInt64 {
        lock.lock()
        defer { lock.unlock() }
        return escapeGeneration
    }

    func windowDidResignKey(_ notification: Notification) {
        lock.lock()
        blurGeneration &+= 1
        lock.unlock()
    }
}

@_cdecl("aera_configure_floating_window")
public func aera_configure_floating_window(_ nsWindowPtr: UnsafeMutableRawPointer?) -> Bool {
    guard let ptr = nsWindowPtr else { return false }
    let window = Unmanaged<NSWindow>.fromOpaque(ptr).takeUnretainedValue()
    let apply = {
        AeraFloatingPanelController.shared.attachWebviewWindow(window)
    }
    if Thread.isMainThread {
        apply()
    } else {
        DispatchQueue.main.sync(execute: apply)
    }
    return true
}

@_cdecl("aera_show_floating_window")
public func aera_show_floating_window(
    _ nsWindowPtr: UnsafeMutableRawPointer?,
    _ anchorPtr: UnsafePointer<CChar>?,
    _ width: Double,
    _ height: Double,
    _ shouldFocus: Bool
) -> Bool {
    let anchor = anchorPtr.map { String(cString: $0) } ?? "text"
    var result = false
    let apply = {
        if let ptr = nsWindowPtr {
            let window = Unmanaged<NSWindow>.fromOpaque(ptr).takeUnretainedValue()
            AeraFloatingPanelController.shared.attachWebviewWindow(window)
        }
        result = AeraFloatingPanelController.shared.showAndPosition(
            anchor: anchor,
            width: width,
            height: height,
            shouldFocus: shouldFocus
        )
    }
    if Thread.isMainThread {
        apply()
    } else {
        DispatchQueue.main.sync(execute: apply)
    }
    return result
}

@_cdecl("aera_hide_floating_window")
public func aera_hide_floating_window() -> Bool {
    let apply = {
        AeraFloatingPanelController.shared.hide()
    }
    if Thread.isMainThread {
        apply()
    } else {
        DispatchQueue.main.sync(execute: apply)
    }
    return true
}

@_cdecl("aera_floating_panel_blur_generation")
public func aera_floating_panel_blur_generation() -> UInt64 {
    return AeraFloatingPanelController.shared.currentBlurGeneration()
}

@_cdecl("aera_floating_panel_escape_generation")
public func aera_floating_panel_escape_generation() -> UInt64 {
    return AeraFloatingPanelController.shared.currentEscapeGeneration()
}

@_cdecl("aera_start_floating_window_drag")
public func aera_start_floating_window_drag() -> Bool {
    DispatchQueue.main.async {
        AeraFloatingPanelController.shared.startDrag()
    }
    return true
}

@_cdecl("aera_clipboard_file_paths")
public func aera_clipboard_file_paths() -> UnsafeMutablePointer<CChar>? {
    var paths: [String] = []
    let readPasteboard = {
        let pb = NSPasteboard.general
        if let urls = pb.readObjects(
            forClasses: [NSURL.self],
            options: [.urlReadingFileURLsOnly: true]
        ) as? [URL] {
            for url in urls where url.isFileURL {
                let p = url.path
                var isDir: ObjCBool = false
                if FileManager.default.fileExists(atPath: p, isDirectory: &isDir), !isDir.boolValue {
                    paths.append(p)
                }
            }
        }
    }
    if Thread.isMainThread {
        readPasteboard()
    } else {
        DispatchQueue.main.sync(execute: readPasteboard)
    }
    return makeCString(["ok": true, "paths": paths])
}

// MARK: - Native macOS Voice Engine (AVAudioEngine + SFSpeechRecognizer + AVSpeechSynthesizer)

private final class AeraVoiceEngine: NSObject, AVSpeechSynthesizerDelegate, @unchecked Sendable {
    static let shared = AeraVoiceEngine()

    private let lock = NSLock()
    private let audioQueue = DispatchQueue(label: "com.aera.voice.audio")
    private var audioEngine: AVAudioEngine?
    private let synthesizer = AVSpeechSynthesizer()
    private var recognitionRequest: SFSpeechAudioBufferRecognitionRequest?
    private var recognitionTask: SFSpeechRecognitionTask?
    private var speechRecognizer: SFSpeechRecognizer?

    private var state: String = "idle" // idle | listening | user_speaking | paused | speaking
    private var audioLevel: Double = 0.0
    private var waveform: [Double] = Array(repeating: 0.08, count: 16)
    private var partialTranscript: String = ""
    private var finalTranscript: String = ""
    private var utteranceReady: Bool = false
    private var speechFinished: Bool = false
    private var lastError: String? = nil
    private var lastSpeechActivity: Date = Date.distantPast
    private var activeLocale: String = "id-ID"
    private var sessionToken: UInt64 = 0
    private var speakTick: Double = 0.0

    private override init() {
        super.init()
        synthesizer.delegate = self
    }

    func permissionsStatus() -> [String: Any] {
        let micStatus: String
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: micStatus = "authorized"
        case .denied: micStatus = "denied"
        case .restricted: micStatus = "restricted"
        case .notDetermined: micStatus = "not_determined"
        @unknown default: micStatus = "unknown"
        }

        let speechStatus: String
        switch SFSpeechRecognizer.authorizationStatus() {
        case .authorized: speechStatus = "authorized"
        case .denied: speechStatus = "denied"
        case .restricted: speechStatus = "restricted"
        case .notDetermined: speechStatus = "not_determined"
        @unknown default: speechStatus = "unknown"
        }

        return [
            "ok": true,
            "microphone": micStatus,
            "speech": speechStatus,
            "ready": (micStatus == "authorized" && speechStatus == "authorized")
        ]
    }

    func requestPermissions() -> [String: Any] {
        // Guard against macOS TCC SIGABRT if Info.plist usage descriptions are missing from the binary
        let hasMicDesc = Bundle.main.object(forInfoDictionaryKey: "NSMicrophoneUsageDescription") != nil
        let hasSpeechDesc = Bundle.main.object(forInfoDictionaryKey: "NSSpeechRecognitionUsageDescription") != nil
        if !hasMicDesc || !hasSpeechDesc {
            return [
                "ok": true,
                "microphone": "denied",
                "speech": "denied",
                "ready": false,
                "error": "Missing macOS Info.plist privacy descriptions. Rebuild the app cleanly."
            ]
        }
        if AVCaptureDevice.authorizationStatus(for: .audio) == .notDetermined {
            let sem = DispatchSemaphore(value: 0)
            AVCaptureDevice.requestAccess(for: .audio) { _ in sem.signal() }
            _ = sem.wait(timeout: .now() + 25)
        }
        if SFSpeechRecognizer.authorizationStatus() == .notDetermined {
            let sem = DispatchSemaphore(value: 0)
            SFSpeechRecognizer.requestAuthorization { _ in sem.signal() }
            _ = sem.wait(timeout: .now() + 25)
        }
        return permissionsStatus()
    }

    // Detach audio engine & speech objects under lock, then tear them down OUTSIDE lock to prevent
    // AB-BA deadlock between CoreAudio's real-time render thread and audioEngine.stop().
    private func detachAudioHandlesLocked() -> (AVAudioEngine?, SFSpeechAudioBufferRecognitionRequest?, SFSpeechRecognitionTask?) {
        sessionToken &+= 1
        let engine = audioEngine
        let req = recognitionRequest
        let task = recognitionTask
        audioEngine = nil
        recognitionRequest = nil
        recognitionTask = nil
        return (engine, req, task)
    }

    private func teardownAudioHandles(
        _ handles: (AVAudioEngine?, SFSpeechAudioBufferRecognitionRequest?, SFSpeechRecognitionTask?)
    ) {
        let (engine, req, task) = handles
        if let engine = engine {
            engine.inputNode.removeTap(onBus: 0)
            if engine.isRunning {
                engine.stop()
            }
            engine.reset()
        }
        req?.endAudio()
        task?.cancel()
    }

    private func teardownAudioAsync(
        _ handles: (AVAudioEngine?, SFSpeechAudioBufferRecognitionRequest?, SFSpeechRecognitionTask?)
    ) {
        if handles.0 == nil && handles.1 == nil && handles.2 == nil { return }
        audioQueue.async {
            self.teardownAudioHandles(handles)
        }
    }

    func startListening(localeId: String) -> [String: Any] {
        let mic = AVCaptureDevice.authorizationStatus(for: .audio)
        let sp = SFSpeechRecognizer.authorizationStatus()
        if mic != .authorized || sp != .authorized {
            return [
                "ok": false,
                "error": "Microphone and Speech Recognition permissions are required for Voice Mode."
            ]
        }

        // Serialize audio engine start/stop on audioQueue so concurrent calls never race
        return audioQueue.sync {
            lock.lock()
            let prevHandles = detachAudioHandlesLocked()
            let shouldStopTTS = synthesizer.isSpeaking
            lock.unlock()

            if shouldStopTTS {
                synthesizer.stopSpeaking(at: .immediate)
            }
            teardownAudioHandles(prevHandles)

            let resolvedLocale = localeId.isEmpty ? "id-ID" : localeId
            let recognizer = SFSpeechRecognizer(locale: Locale(identifier: resolvedLocale))
                ?? SFSpeechRecognizer(locale: Locale(identifier: "en-US"))
                ?? SFSpeechRecognizer()
            guard let recognizer = recognizer, recognizer.isAvailable else {
                lock.lock()
                lastError = "macOS Speech Recognizer is currently unavailable."
                state = "idle"
                lock.unlock()
                return ["ok": false, "error": "macOS Speech Recognizer is currently unavailable."]
            }

            let engine = AVAudioEngine()
            let inputNode = engine.inputNode
            let hwFormat = inputNode.inputFormat(forBus: 0)
            let outFormat = inputNode.outputFormat(forBus: 0)
            let validHw = hwFormat.sampleRate > 0 && hwFormat.channelCount > 0
            let validOut = outFormat.sampleRate > 0 && outFormat.channelCount > 0
            guard validHw || validOut else {
                lock.lock()
                lastError = "No active microphone input device detected."
                state = "idle"
                lock.unlock()
                return ["ok": false, "error": "No active microphone input device detected."]
            }

            let request = SFSpeechAudioBufferRecognitionRequest()
            request.shouldReportPartialResults = true

            lock.lock()
            sessionToken &+= 1
            let myToken = sessionToken
            activeLocale = resolvedLocale
            speechRecognizer = recognizer
            audioEngine = engine
            recognitionRequest = request
            partialTranscript = ""
            finalTranscript = ""
            utteranceReady = false
            speechFinished = false
            lastError = nil
            lastSpeechActivity = Date.distantPast
            audioLevel = 0.0
            waveform = Array(repeating: 0.08, count: 16)
            state = "listening"
            lock.unlock()

            // Remove any stale tap defensively, then install tap with hardware format (nil = native format)
            inputNode.removeTap(onBus: 0)
            let tapFormat: AVAudioFormat? = validOut ? outFormat : nil
            inputNode.installTap(onBus: 0, bufferSize: 1024, format: tapFormat) { [weak self, weak request] buffer, _ in
                request?.append(buffer)
                self?.processAudioBuffer(buffer, expectedToken: myToken)
            }

            engine.prepare()
            do {
                try engine.start()
            } catch {
                lock.lock()
                let handles = detachAudioHandlesLocked()
                lastError = "Failed to start microphone audio engine: \(error.localizedDescription)"
                state = "idle"
                lock.unlock()
                teardownAudioHandles(handles)
                return ["ok": false, "error": "Failed to start microphone audio engine: \(error.localizedDescription)"]
            }

            let task = recognizer.recognitionTask(with: request) { [weak self] result, error in
                guard let self = self else { return }
                var handlesToTeardown: (AVAudioEngine?, SFSpeechAudioBufferRecognitionRequest?, SFSpeechRecognitionTask?)? = nil

                self.lock.lock()
                if self.sessionToken != myToken {
                    self.lock.unlock()
                    return
                }

                if let result = result {
                    let text = result.bestTranscription.formattedString.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !text.isEmpty {
                        self.partialTranscript = text
                        self.lastSpeechActivity = Date()
                        if self.state == "listening" {
                            self.state = "user_speaking"
                        }
                        if result.isFinal {
                            self.finalTranscript = text
                            self.utteranceReady = true
                            handlesToTeardown = self.detachAudioHandlesLocked()
                            self.state = "paused"
                        }
                    }
                }
                if let error = error {
                    let nsErr = error as NSError
                    if self.state == "listening" || self.state == "user_speaking" {
                        if !self.partialTranscript.isEmpty {
                            self.finalTranscript = self.partialTranscript
                            self.utteranceReady = true
                            handlesToTeardown = self.detachAudioHandlesLocked()
                            self.state = "paused"
                        } else if nsErr.code != 216 && nsErr.code != 203 && nsErr.code != 1110 {
                            self.lastError = error.localizedDescription
                        }
                    }
                }
                self.lock.unlock()

                if let handles = handlesToTeardown {
                    self.teardownAudioAsync(handles)
                }
            }

            lock.lock()
            if sessionToken == myToken {
                recognitionTask = task
            } else {
                task.cancel()
            }
            lock.unlock()

            return ["ok": true, "state": "listening"]
        }
    }

    private func processAudioBuffer(_ buffer: AVAudioPCMBuffer, expectedToken: UInt64) {
        guard buffer.format.commonFormat == .pcmFormatFloat32,
              let channelData = buffer.floatChannelData?[0] else { return }
        let frameCount = Int(buffer.frameLength)
        if frameCount <= 0 { return }

        var sumSq: Float = 0
        let bandCount = 16
        let framesPerBand = max(1, frameCount / bandCount)
        var bands = Array(repeating: 0.08, count: bandCount)

        for b in 0..<bandCount {
            let start = b * framesPerBand
            let end = min(frameCount, start + framesPerBand)
            var bSum: Float = 0
            for i in start..<end {
                let s = channelData[i]
                bSum += s * s
                sumSq += s * s
            }
            let bRms = sqrt(bSum / Float(max(1, end - start)))
            bands[b] = min(1.0, max(0.08, Double(bRms) * 7.5))
        }

        let rms = sqrt(sumSq / Float(frameCount))
        let normalized = min(1.0, max(0.0, Double(rms) * 7.2))

        // Non-blocking try() on CoreAudio real-time thread so it can NEVER deadlock with audioEngine.stop()!
        guard lock.try() else { return }
        if sessionToken == expectedToken {
            audioLevel = audioLevel * 0.45 + normalized * 0.55
            for b in 0..<bandCount {
                waveform[b] = waveform[b] * 0.45 + bands[b] * 0.55
            }
            if normalized > 0.06 {
                lastSpeechActivity = Date()
                if state == "listening" {
                    state = "user_speaking"
                }
            }
        }
        lock.unlock()
    }

    func pauseListening() -> [String: Any] {
        lock.lock()
        let handles = detachAudioHandlesLocked()
        if state == "listening" || state == "user_speaking" {
            state = "paused"
        }
        let nextState = state
        audioLevel = 0.0
        waveform = Array(repeating: 0.08, count: 16)
        lock.unlock()
        teardownAudioAsync(handles)
        return ["ok": true, "state": nextState]
    }

    func stopSession() -> [String: Any] {
        lock.lock()
        let handles = detachAudioHandlesLocked()
        let shouldStopTTS = synthesizer.isSpeaking
        state = "idle"
        audioLevel = 0.0
        waveform = Array(repeating: 0.08, count: 16)
        partialTranscript = ""
        finalTranscript = ""
        utteranceReady = false
        speechFinished = false
        lastError = nil
        lock.unlock()
        teardownAudioAsync(handles)
        if shouldStopTTS {
            synthesizer.stopSpeaking(at: .immediate)
        }
        return ["ok": true, "state": "idle"]
    }

    func speakText(_ rawText: String, localeId: String) -> [String: Any] {
        let cleaned = sanitizeForSpeech(rawText)
        guard !cleaned.isEmpty else {
            return ["ok": false, "error": "Empty speech text"]
        }

        lock.lock()
        let handles = detachAudioHandlesLocked()
        let shouldStopTTS = synthesizer.isSpeaking
        speechFinished = false
        state = "speaking"
        speakTick = 0.0
        lock.unlock()

        teardownAudioAsync(handles)
        if shouldStopTTS {
            synthesizer.stopSpeaking(at: .immediate)
        }

        let utterance = AVSpeechUtterance(string: cleaned)
        let preferredLocale = localeId.isEmpty ? activeLocale : localeId
        if let voice = AVSpeechSynthesisVoice(language: preferredLocale)
            ?? AVSpeechSynthesisVoice(language: "id-ID")
            ?? AVSpeechSynthesisVoice(language: "en-US") {
            utterance.voice = voice
        }
        utterance.rate = AVSpeechUtteranceDefaultSpeechRate * 1.03
        utterance.pitchMultiplier = 1.0
        synthesizer.speak(utterance)

        return ["ok": true, "state": "speaking"]
    }

    func stopSpeaking() -> [String: Any] {
        lock.lock()
        let shouldStopTTS = synthesizer.isSpeaking
        if state == "speaking" {
            state = "paused"
            speechFinished = true
        }
        lock.unlock()
        if shouldStopTTS {
            synthesizer.stopSpeaking(at: .immediate)
        }
        return ["ok": true]
    }

    func pollState() -> [String: Any] {
        var handlesToTeardown: (AVAudioEngine?, SFSpeechAudioBufferRecognitionRequest?, SFSpeechRecognitionTask?)? = nil

        lock.lock()
        // Auto-finalize utterance after 1.35s of silence once user has spoken words
        if (state == "listening" || state == "user_speaking")
            && !partialTranscript.isEmpty
            && lastSpeechActivity != Date.distantPast
            && Date().timeIntervalSince(lastSpeechActivity) >= 1.35 {
            finalTranscript = partialTranscript
            utteranceReady = true
            handlesToTeardown = detachAudioHandlesLocked()
            state = "paused"
        }

        // Gentle organic waveform motion while AVSpeechSynthesizer is speaking
        if state == "speaking" && synthesizer.isSpeaking {
            speakTick += 0.35
            var bars: [Double] = []
            for i in 0..<16 {
                let wave = abs(sin(speakTick + Double(i) * 0.52) * cos(speakTick * 0.65 - Double(i) * 0.25))
                bars.append(min(0.95, max(0.14, 0.22 + wave * 0.68)))
            }
            waveform = bars
            audioLevel = 0.38 + abs(sin(speakTick)) * 0.35
        }

        let readyNow = utteranceReady
        let finalNow = finalTranscript
        if utteranceReady {
            utteranceReady = false
        }

        let finishedNow = speechFinished
        if speechFinished {
            speechFinished = false
        }

        let snapshot: [String: Any] = [
            "ok": true,
            "state": state,
            "audio_level": audioLevel,
            "waveform": waveform,
            "partial_transcript": partialTranscript,
            "final_transcript": finalNow,
            "utterance_ready": readyNow,
            "is_speaking": synthesizer.isSpeaking,
            "speech_finished": finishedNow,
            "error": lastError as Any
        ]
        lock.unlock()

        if let handles = handlesToTeardown {
            teardownAudioAsync(handles)
        }

        return snapshot
    }

    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        lock.lock()
        if state == "speaking" {
            state = "paused"
        }
        audioLevel = 0.0
        waveform = Array(repeating: 0.08, count: 16)
        speechFinished = true
        lock.unlock()
    }

    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didCancel utterance: AVSpeechUtterance) {
        lock.lock()
        if state == "speaking" {
            state = "paused"
        }
        audioLevel = 0.0
        waveform = Array(repeating: 0.08, count: 16)
        speechFinished = true
        lock.unlock()
    }

    private func sanitizeForSpeech(_ raw: String) -> String {
        var s = raw
        // Strip fenced code blocks so TTS does not read raw code syntax aloud
        if let regex = try? NSRegularExpression(pattern: "```[\\s\\S]*?```", options: []) {
            s = regex.stringByReplacingMatches(in: s, range: NSRange(s.startIndex..., in: s), withTemplate: " ")
        }
        // Convert markdown links [label](url) -> label
        if let regex = try? NSRegularExpression(pattern: "\\[([^\\]]+)\\]\\([^\\)]+\\)", options: []) {
            s = regex.stringByReplacingMatches(in: s, range: NSRange(s.startIndex..., in: s), withTemplate: "$1")
        }
        for token in ["**", "__", "##", "#", "`", "*", "> "] {
            s = s.replacingOccurrences(of: token, with: "")
        }
        return s.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

@_cdecl("aera_voice_permissions_status")
public func aera_voice_permissions_status() -> UnsafeMutablePointer<CChar>? {
    return makeCString(AeraVoiceEngine.shared.permissionsStatus())
}

@_cdecl("aera_voice_request_permissions")
public func aera_voice_request_permissions() -> UnsafeMutablePointer<CChar>? {
    return makeCString(AeraVoiceEngine.shared.requestPermissions())
}

@_cdecl("aera_voice_start_listening")
public func aera_voice_start_listening(_ localePtr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>? {
    let locale = localePtr.map { String(cString: $0) } ?? "id-ID"
    return makeCString(AeraVoiceEngine.shared.startListening(localeId: locale))
}

@_cdecl("aera_voice_pause_listening")
public func aera_voice_pause_listening() -> UnsafeMutablePointer<CChar>? {
    return makeCString(AeraVoiceEngine.shared.pauseListening())
}

@_cdecl("aera_voice_stop_session")
public func aera_voice_stop_session() -> UnsafeMutablePointer<CChar>? {
    return makeCString(AeraVoiceEngine.shared.stopSession())
}

@_cdecl("aera_voice_poll_state")
public func aera_voice_poll_state() -> UnsafeMutablePointer<CChar>? {
    return makeCString(AeraVoiceEngine.shared.pollState())
}

@_cdecl("aera_voice_speak_text")
public func aera_voice_speak_text(_ payloadPtr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>? {
    guard let raw = payloadPtr.map({ String(cString: $0) }),
          let data = raw.data(using: .utf8),
          let dict = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
          let text = dict["text"] as? String else {
        return makeCString(["ok": false, "error": "Missing text"])
    }
    let locale = (dict["locale"] as? String) ?? "id-ID"
    return makeCString(AeraVoiceEngine.shared.speakText(text, localeId: locale))
}

@_cdecl("aera_voice_stop_speaking")
public func aera_voice_stop_speaking() -> UnsafeMutablePointer<CChar>? {
    return makeCString(AeraVoiceEngine.shared.stopSpeaking())
}
