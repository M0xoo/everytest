import AVFoundation
import Contacts
import CoreLocation
import EventKit
import Photos
import Security
import UIKit
import UserNotifications

/// Writes into a file what reached the app.
enum Told {
    static let path = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0].appendingPathComponent("told.json")
    static var state: [String: Any] = [
        "taps": 0, "touches": 0, "apart": 0, "doubles": 0, "holds": 0, "returns": 0, "leaves": 0, "scrolled": 0,
        "text": "", "side": "", "link": "", "keyboard": false, "was dark": false,
    ]

    /// When a finger last let go, or the page last moved.
    static var rested: Date?

    static func tell(_ name: String, _ value: Any) {
        state[name] = value
        try? JSONSerialization.data(withJSONObject: state).write(to: path, options: .atomic)
    }

    static func count(_ name: String) {
        tell(name, (state[name] as? Int ?? 0) + 1)
    }
}

/// How often the app was started since the keychain was emptied, or the error of the keychain.
func startsInKeychain() -> Int {
    let item: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrAccount as String: "starts"]
    var found: CFTypeRef?
    SecItemCopyMatching(item.merging([kSecReturnData as String: true]) { $1 } as CFDictionary, &found)
    let starts = (found as? Data).flatMap { Int(String(decoding: $0, as: UTF8.self)) } ?? 0
    SecItemDelete(item as CFDictionary)
    let status = SecItemAdd(item.merging([kSecValueData as String: Data("\(starts + 1)".utf8)]) { $1 } as CFDictionary, nil)
    return status == errSecSuccess ? starts + 1 : Int(status)
}

/// What the system says to an app that asks whether it may: 2 is no, and 3 is yes.
func answers() -> [String: Int] {
    [
        "calendar": EKEventStore.authorizationStatus(for: .event).rawValue,
        "camera": AVCaptureDevice.authorizationStatus(for: .video).rawValue,
        "contacts": CNContactStore.authorizationStatus(for: .contacts).rawValue,
        "microphone": AVCaptureDevice.authorizationStatus(for: .audio).rawValue,
        "photos": PHPhotoLibrary.authorizationStatus(for: .readWrite).rawValue,
    ]
}

/// Tells how a finger went: how many milliseconds it rested, moved and rested again before it was lifted.
final class Watched: UIWindow {
    private var began = 0.0
    private var moves: [(at: Double, y: CGFloat)] = []

    override func sendEvent(_ event: UIEvent) {
        super.sendEvent(event)
        guard let touch = event.allTouches?.first else { return }
        let at = (touch.timestamp * 1000).rounded()
        switch touch.phase {
        case .began:
            (began, moves) = (at, [])
            Told.tell("waited", Told.rested.map { Date().timeIntervalSince($0) > 24 } ?? false)
        case .moved: moves.append((at, touch.location(in: nil).y))
        case .ended:
            Told.rested = Date()
            guard let first = moves.first, let last = moves.last else { return }
            Told.tell("finger", ["rests": first.at - began, "moves": last.at - first.at, "stays": at - last.at])
            Told.tell("finger ends", Int(last.y))
        default: break
        }
    }
}

@main
final class Effects: UIResponder, UIApplicationDelegate, CLLocationManagerDelegate {
    var window: UIWindow?
    private let places = CLLocationManager()
    private var been: Set<[Double]> = []
    private var began = Date()
    private let page = Page()

    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        let kept = UserDefaults.standard
        kept.set(kept.integer(forKey: "starts") + 1, forKey: "starts")
        // The app may be ended at any time.
        kept.synchronize()
        Told.tell("starts", kept.integer(forKey: "starts"))
        Told.tell("starts in keychain", startsInKeychain())
        Told.tell("arguments", Array(CommandLine.arguments.dropFirst()))
        Told.tell("answers", answers())

        let center = NotificationCenter.default
        center.addObserver(forName: UIResponder.keyboardDidShowNotification, object: nil, queue: nil) { _ in Told.tell("keyboard", true) }
        center.addObserver(forName: UIResponder.keyboardDidHideNotification, object: nil, queue: nil) { _ in Told.tell("keyboard", false) }
        UIDevice.current.beginGeneratingDeviceOrientationNotifications()
        center.addObserver(forName: UIDevice.orientationDidChangeNotification, object: nil, queue: nil) { _ in
            Told.tell("held", UIDevice.current.orientation.rawValue)
        }
        places.delegate = self
        Told.tell("may be found", places.authorizationStatus.rawValue)
        places.startUpdatingLocation()

        window = Watched(frame: UIScreen.main.bounds)
        window?.rootViewController = page
        window?.makeKeyAndVisible()
        return true
    }

    func application(_ application: UIApplication, open url: URL, options: [UIApplication.OpenURLOptionsKey: Any]) -> Bool {
        Told.tell("link", url.absoluteString)
        return true
    }

    func applicationDidEnterBackground(_ application: UIApplication) {
        Told.count("leaves")
    }

    func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        Told.tell("may be found", manager.authorizationStatus.rawValue)
    }

    func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let place = locations.last?.coordinate else { return }
        let sides = [place.latitude, place.longitude].map { ($0 * 10_000).rounded() / 10_000 }
        Told.tell("place", sides)
        // Where the phone is before every flow.
        if sides != [1, 1] {
            if been.isEmpty { began = Date() }
            been.insert(sides)
            Told.tell("on the way", been.count > 2)
            Told.tell("took long", Date().timeIntervalSince(began) > 40)
        }
        page.late.text = "Now at \(sides[0]) and \(sides[1])"
    }

    func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {}
}

/// Hears every finger, and which two are a double tap.
final class Twice: UILabel {
    private var last: TimeInterval?

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        super.touchesBegan(touches, with: event)
        guard let now = touches.first?.timestamp else { return }
        Told.tell("apart", last.map { Int(((now - $0) * 1000).rounded()) } ?? 0)
        last = now
        Told.count("touches")
    }

    @objc func doubled() {
        Told.count("doubles")
    }
}

final class Page: UIViewController, UIScrollViewDelegate, UITextFieldDelegate {
    let late = UILabel()

    override var supportedInterfaceOrientations: UIInterfaceOrientationMask { .all }

    private func button(_ title: String, _ act: @escaping () -> Void) -> UIButton {
        let button = UIButton(type: .system, primaryAction: UIAction(title: title) { _ in act() })
        button.heightAnchor.constraint(equalToConstant: 44).isActive = true
        return button
    }

    private func label(_ text: String, height: CGFloat) -> UILabel {
        let label = UILabel()
        label.text = text
        label.heightAnchor.constraint(equalToConstant: height).isActive = true
        return label
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        let ticks = UserDefaults.standard.bool(forKey: "ticks")
        if ticks || UserDefaults.standard.bool(forKey: "flashes") {
            let clock = UILabel(frame: CGRect(x: 200, y: 70, width: 150, height: 24))
            var ticked = 0
            // While the page is moved as well.
            let timer = Timer(timeInterval: 0.1, repeats: true) { [unowned self] _ in
                ticked += 1
                if ticks { clock.text = "Tick \(ticked)" }
                view.bringSubviewToFront(clock)
                view.backgroundColor = UIColor(hue: (CGFloat(ticked) * 0.137).truncatingRemainder(dividingBy: 1), saturation: 0.5, brightness: 1, alpha: 1)
            }
            view.addSubview(clock)
            RunLoop.main.add(timer, forMode: .common)
        }
        if UserDefaults.standard.bool(forKey: "notifies") {
            let ask = button("Notify me") { [late] in
                UNUserNotificationCenter.current().requestAuthorization(options: [.alert]) { may, _ in
                    DispatchQueue.main.async {
                        Told.tell("may notify", may)
                        late.text = "Answered"
                    }
                }
            }
            ask.frame = CGRect(x: 200, y: 110, width: 150, height: 44)
            ask.layer.zPosition = 1
            DispatchQueue.main.async { [unowned self] in view.addSubview(ask) }
        }
        // A change that comes while the app starts is none for the page.
        Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [unowned self] timer in
            guard traitCollection.userInterfaceStyle == .dark else { return }
            Told.tell("was dark", true)
            late.text = "It is dark"
            timer.invalidate()
        }

        let twice = Twice()
        twice.text = "Double me"
        twice.isUserInteractionEnabled = true
        twice.heightAnchor.constraint(equalToConstant: 44).isActive = true
        let doubles = UITapGestureRecognizer(target: twice, action: #selector(Twice.doubled))
        doubles.numberOfTapsRequired = 2
        doubles.cancelsTouchesInView = false
        twice.addGestureRecognizer(doubles)

        let hold = button("Hold me") {}
        hold.addGestureRecognizer(UILongPressGestureRecognizer(target: self, action: #selector(held)))

        let field = UITextField()
        field.placeholder = "Write here"
        field.borderStyle = .roundedRect
        field.autocapitalizationType = .none
        field.autocorrectionType = .no
        field.smartQuotesType = .no
        field.smartDashesType = .no
        field.smartInsertDeleteType = .no
        field.spellCheckingType = .no
        field.delegate = self
        field.heightAnchor.constraint(equalToConstant: 44).isActive = true
        field.addAction(UIAction { [unowned field] _ in Told.tell("text", field.text ?? "") }, for: .editingChanged)

        let later = button("Later") { [late] in
            DispatchQueue.main.asyncAfter(deadline: .now() + 6) { late.text = "Came late" }
        }
        late.heightAnchor.constraint(equalToConstant: 24).isActive = true
        let never = button("Not now") {}
        never.isEnabled = false
        let locked = UISwitch()
        locked.accessibilityLabel = "Locked"
        locked.isEnabled = false
        locked.isOn = true

        let near = button("Near") { Told.tell("side", "near") }
        near.isSelected = true
        near.widthAnchor.constraint(equalToConstant: 200).isActive = true
        let far = button("Far") { Told.tell("side", "far") }
        far.widthAnchor.constraint(equalToConstant: 100).isActive = true
        let pair = UIStackView(arrangedSubviews: [near, far])
        pair.accessibilityIdentifier = "pair"

        let list = UIStackView(arrangedSubviews: [button("Tap me") { Told.count("taps") }, twice, hold, field, later, late, never, locked, pair])
        list.accessibilityIdentifier = "list"
        list.axis = .vertical
        list.alignment = .leading
        for row in 1...60 {
            let text = label("Row \(row)", height: 60)
            if row % 2 == 1 { text.backgroundColor = .systemGray }
            list.addArrangedSubview(text)
            text.widthAnchor.constraint(equalTo: list.widthAnchor).isActive = true
        }

        let page = UIScrollView()
        page.delegate = self
        page.keyboardDismissMode = UserDefaults.standard.bool(forKey: "dismisses") ? .onDrag : .none
        for (inner, outer) in [(page, view!), (list, page)] as [(UIView, UIView)] {
            inner.translatesAutoresizingMaskIntoConstraints = false
            outer.addSubview(inner)
            NSLayoutConstraint.activate([
                inner.topAnchor.constraint(equalTo: outer.topAnchor), inner.bottomAnchor.constraint(equalTo: outer.bottomAnchor),
                inner.leadingAnchor.constraint(equalTo: outer.leadingAnchor), inner.trailingAnchor.constraint(equalTo: outer.trailingAnchor),
            ])
        }
        list.widthAnchor.constraint(equalTo: page.widthAnchor).isActive = true
    }

    @objc private func held(_ press: UILongPressGestureRecognizer) {
        if press.state == .began { Told.count("holds") }
    }

    func scrollViewDidScroll(_ page: UIScrollView) {
        Told.rested = Date()
        Told.tell("scrolled", Int((page.contentOffset.y + page.adjustedContentInset.top).rounded()))
    }

    func textFieldShouldReturn(_ field: UITextField) -> Bool {
        Told.count("returns")
        return true
    }
}
