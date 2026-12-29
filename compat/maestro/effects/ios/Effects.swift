import CoreLocation
import Security
import UIKit

/// Writes into a file what reached the app.
enum Told {
    static let path = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0].appendingPathComponent("told.json")
    static var state: [String: Any] = [
        "taps": 0, "touches": 0, "apart": 0, "doubles": 0, "holds": 0, "returns": 0, "leaves": 0, "scrolled": 0,
        "text": "", "side": "", "link": "", "keyboard": false,
    ]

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

@main
final class Effects: UIResponder, UIApplicationDelegate, CLLocationManagerDelegate {
    var window: UIWindow?
    private let places = CLLocationManager()

    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        let kept = UserDefaults.standard
        kept.set(kept.integer(forKey: "starts") + 1, forKey: "starts")
        // The app may be ended at any time.
        kept.synchronize()
        Told.tell("starts", kept.integer(forKey: "starts"))
        Told.tell("starts in keychain", startsInKeychain())
        Told.tell("arguments", Array(CommandLine.arguments.dropFirst()))

        let center = NotificationCenter.default
        center.addObserver(forName: UIResponder.keyboardDidShowNotification, object: nil, queue: nil) { _ in Told.tell("keyboard", true) }
        center.addObserver(forName: UIResponder.keyboardDidHideNotification, object: nil, queue: nil) { _ in Told.tell("keyboard", false) }
        UIDevice.current.beginGeneratingDeviceOrientationNotifications()
        center.addObserver(forName: UIDevice.orientationDidChangeNotification, object: nil, queue: nil) { _ in
            Told.tell("held", UIDevice.current.orientation.rawValue)
        }
        places.delegate = self

        window = UIWindow(frame: UIScreen.main.bounds)
        window?.rootViewController = Page()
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
        if [.authorizedAlways, .authorizedWhenInUse].contains(manager.authorizationStatus) { manager.startUpdatingLocation() }
    }

    func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let place = locations.last?.coordinate else { return }
        Told.tell("place", [place.latitude, place.longitude].map { ($0 * 10_000).rounded() / 10_000 })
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
    private let late = UILabel()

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

        let near = button("Near") { Told.tell("side", "near") }
        near.isSelected = true
        near.widthAnchor.constraint(equalToConstant: 200).isActive = true
        let far = button("Far") { Told.tell("side", "far") }
        far.widthAnchor.constraint(equalToConstant: 100).isActive = true
        let pair = UIStackView(arrangedSubviews: [near, far])
        pair.accessibilityIdentifier = "pair"

        let list = UIStackView(arrangedSubviews: [button("Tap me") { Told.count("taps") }, twice, hold, field, later, late, never, pair])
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
        Told.tell("scrolled", Int((page.contentOffset.y + page.adjustedContentInset.top).rounded()))
    }

    func textFieldShouldReturn(_ field: UITextField) -> Bool {
        Told.count("returns")
        return true
    }
}
