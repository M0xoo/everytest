
// Made-up data for scripts, with the names that Datafaker has for it. Added to the end of `maestro.ts`.

const LOWER = "abcdefghijklmnopqrstuvwxyz";
const DIGITS = "0123456789";
const FIRST_NAMES = ["Ada", "Alan", "Grace", "Linus", "Margaret", "Dennis", "Barbara", "Edsger"];
const LAST_NAMES = ["Lovelace", "Turing", "Hopper", "Hamilton", "Ritchie", "Liskov", "Dijkstra", "Kay"];
const CITIES = ["Lisbon", "Toronto", "Nairobi", "Osaka", "Bogota", "Oslo", "Chennai", "Perth"];
const COUNTRIES = ["Portugal", "Canada", "Kenya", "Japan", "Colombia", "Norway", "India", "Australia"];
const COUNTRY_CODES = ["pt", "ca", "ke", "jp", "co", "no", "in", "au"];
const STATES = ["California", "Texas", "Oregon", "Vermont", "Ohio", "Utah", "Maine", "Georgia"];
const STATE_CODES = ["CA", "TX", "OR", "VT", "OH", "UT", "ME", "GA"];
const STREETS = ["Oak Street", "Mill Lane", "Station Road", "Hill Avenue", "River Drive", "Church Street"];
const COLORS = ["red", "green", "blue", "orange", "purple", "teal", "gold", "silver"];
const WORDS = ["amber", "bridge", "candle", "delta", "ember", "forest", "garden", "harbor", "island", "jungle", "kettle", "lantern"];
const COMPANIES = ["Acme", "Globex", "Initech", "Umbrella", "Hooli", "Stark", "Wayne", "Wonka"];
const SUFFIXES = ["Inc", "LLC", "Group", "and Sons"];
const INDUSTRIES = ["Banking", "Biotechnology", "Education", "Logistics", "Publishing", "Telecommunications"];
const JOBS = ["Accountant", "Architect", "Designer", "Engineer", "Nurse", "Teacher"];
const DEPARTMENTS = ["Books", "Clothing", "Electronics", "Garden", "Music", "Toys"];
const MATERIALS = ["Cotton", "Leather", "Linen", "Steel", "Wood", "Wool"];
const PRODUCTS = ["Bag", "Bottle", "Chair", "Clock", "Lamp", "Table"];

const oneOf = (list) => list[Math.floor(Math.random() * list.length)];
const several = (letters, count) => Array.from({ length: count }, () => oneOf(letters)).join("");
const listOf = (count, make) => Array.from({ length: count }, make);
/** A whole number from `least` up to, but not including, `most`. */
const between = (least, most) => (most > least ? least + Math.floor(Math.random() * (most - least)) : least);
const capital = (text) => text[0].toUpperCase() + text.slice(1);
/** Digits for `#` and letters for `?`. */
const filled = (pattern) => pattern.replace(/[#?]/g, (sign) => several(sign === "#" ? DIGITS : LOWER, 1));
const sentence = (count = 4, more = 6) => `${capital(listOf(count + between(0, more + 1), () => oneOf(WORDS)).join(" "))}.`;

function creditCard() {
  const number = `4${several(DIGITS, 14)}`;
  const doubled = [...number].map((digit, at) => (at % 2 === 0 ? Number(digit) * 2 : Number(digit)));
  const sum = doubled.reduce((sum, digit) => sum + (digit > 9 ? digit - 9 : digit), 0);
  return `${number}${(10 - (sum % 10)) % 10}`.replace(/(.{4})(?=.)/g, "$1-");
}

function uuid() {
  const hex = (count) => several("0123456789abcdef", count);
  return `${hex(8)}-${hex(4)}-4${hex(3)}-${oneOf("89ab")}${hex(3)}-${hex(12)}`;
}

const PROVIDERS = {
  address: {
    buildingNumber: () => String(between(1, 10_000)),
    city: () => oneOf(CITIES),
    cityName: () => oneOf(CITIES),
    country: () => oneOf(COUNTRIES),
    countryCode: () => oneOf(COUNTRY_CODES),
    fullAddress: () => `${between(1, 10_000)} ${oneOf(STREETS)}, ${oneOf(CITIES)}, ${oneOf(STATE_CODES)} ${several(DIGITS, 5)}`,
    latitude: () => (Math.random() * 180 - 90).toFixed(8),
    longitude: () => (Math.random() * 360 - 180).toFixed(8),
    postcode: () => several(DIGITS, 5),
    secondaryAddress: () => `Apt. ${several(DIGITS, 3)}`,
    state: () => oneOf(STATES),
    stateAbbr: () => oneOf(STATE_CODES),
    streetAddress: () => `${between(1, 10_000)} ${oneOf(STREETS)}`,
    streetName: () => oneOf(STREETS),
    zipCode: () => several(DIGITS, 5),
  },
  bool: { bool: () => Math.random() < 0.5 },
  color: { hex: (hasSign = true) => (hasSign ? "#" : "") + several("0123456789ABCDEF", 6), name: () => oneOf(COLORS) },
  commerce: {
    department: () => oneOf(DEPARTMENTS),
    material: () => oneOf(MATERIALS),
    price: (least = 0, most = 100) => (least + Math.random() * (most - least)).toFixed(2),
    productName: () => `${capital(oneOf(COLORS))} ${oneOf(MATERIALS)} ${oneOf(PRODUCTS)}`,
    promotionCode: (digits = 6) => capital(oneOf(WORDS)) + several(DIGITS, digits),
  },
  company: {
    industry: () => oneOf(INDUSTRIES),
    name: () => `${oneOf(COMPANIES)} ${oneOf(SUFFIXES)}`,
    profession: () => oneOf(JOBS).toLowerCase(),
    suffix: () => oneOf(SUFFIXES),
    url: () => `www.${oneOf(COMPANIES).toLowerCase()}.example.com`,
  },
  finance: { creditCard },
  internet: {
    domainName: () => `${oneOf(COMPANIES).toLowerCase()}.example.com`,
    emailAddress: (name) => `${name || `${oneOf(FIRST_NAMES)}.${several(LOWER, 6)}`.toLowerCase()}@example.com`,
    ipV4Address: () => listOf(4, () => between(1, 255)).join("."),
    macAddress: () => listOf(6, () => several("0123456789abcdef", 2)).join(":"),
    password: (least = 8, most = 16) => several(LOWER + DIGITS, between(least, most + 1)),
    safeEmailAddress: () => `${several(LOWER, 10)}@example.com`,
    slug: () => `${oneOf(WORDS)}_${oneOf(WORDS)}`,
    url: () => `https://www.${oneOf(COMPANIES).toLowerCase()}.example.com`,
    username: () => `${oneOf(FIRST_NAMES)}.${oneOf(LAST_NAMES)}`.toLowerCase(),
    uuid,
  },
  job: { field: () => oneOf(INDUSTRIES), position: () => oneOf(JOBS), title: () => oneOf(JOBS) },
  lorem: {
    character: () => several(LOWER + DIGITS, 1),
    characters: (least = 255, most = least) => several(LOWER + DIGITS, between(least, most + 1)),
    paragraph: (sentences = 3) => listOf(sentences, () => sentence()).join(" "),
    paragraphs: (count) => listOf(count, () => listOf(3, () => sentence()).join(" ")),
    sentence: (words, more) => sentence(words, more),
    sentences: (count) => listOf(count, () => sentence()),
    word: () => oneOf(WORDS),
    words: (count = 3) => listOf(count, () => oneOf(WORDS)),
  },
  name: {
    firstName: () => oneOf(FIRST_NAMES),
    fullName: () => `${oneOf(FIRST_NAMES)} ${oneOf(LAST_NAMES)}`,
    lastName: () => oneOf(LAST_NAMES),
    name: () => `${oneOf(FIRST_NAMES)} ${oneOf(LAST_NAMES)}`,
    prefix: () => oneOf(["Mr.", "Mrs.", "Ms.", "Dr."]),
    suffix: () => oneOf(["Jr.", "Sr.", "II", "PhD"]),
    title: () => oneOf(JOBS),
  },
  number: {
    digit: () => several(DIGITS, 1),
    digits: (count) => several(DIGITS, count),
    negative: () => -between(1, 2 ** 31),
    numberBetween: (least, most) => between(Number(least), Number(most)),
    positive: () => between(1, 2 ** 31),
    randomDigit: () => between(0, 10),
    randomDigitNotZero: () => between(1, 10),
    randomDouble: (places, least, most) => Number((least + Math.random() * (most - least)).toFixed(places)),
    randomNumber: (digits = between(1, 10)) => Number(several("123456789", 1) + several(DIGITS, digits - 1)),
  },
  phoneNumber: {
    cellPhone: () => filled("(2##) 555-01##"),
    phoneNumber: () => filled("(2##) 555-01##"),
    phoneNumberInternational: () => filled("+1 2##-555-01##"),
    phoneNumberNational: () => filled("(2##) 555-01##"),
    subscriberNumber: (digits = 4) => several(DIGITS, digits),
  },
  text: {
    text: (least = between(1, 64), most = least) => several(LOWER, between(least, most + 1)),
    character: () => several(LOWER + LOWER.toUpperCase(), 1),
    lowercaseCharacter: () => several(LOWER, 1),
    uppercaseCharacter: () => several(LOWER.toUpperCase(), 1),
  },
};

/** `first_name` and `FirstName` mean `firstName`. */
const plain = (name) => name.replace(/_(.)/g, (_, letter) => letter.toUpperCase()).replace(/^./, (letter) => letter.toLowerCase());

/** Fills in what is like `#{name.first_name}` or `#{number.numberBetween '1','10'}`. */
function expression(text) {
  return text.replace(/#\{\s*([\w]+)\.([\w]+)\s*([^}]*)\}/g, (_, provider, method, given) => {
    const make = PROVIDERS[plain(provider)]?.[plain(method)];
    if (make === undefined) throw new Error(`faker has no ${provider}.${method} in EveryTest`);
    const values = [...given.matchAll(/'([^']*)'/g)].map(([, value]) => (value !== "" && !Number.isNaN(Number(value)) ? Number(value) : value));
    return String(make(...values));
  });
}

const faker = {
  ...Object.fromEntries(Object.entries(PROVIDERS).map(([name, methods]) => [name, () => methods])),
  bothify: filled,
  expression,
  letterify: (pattern) => pattern.replace(/\?/g, () => several(LOWER, 1)),
  numerify: (pattern) => pattern.replace(/#/g, () => several(DIGITS, 1)),
};
