class Greeting {
  constructor(page) {
    this.page = page;
    this.answer = page.getByRole('status');
  }
  async greet(name) {
    await this.page.goto('/');
    await this.page.getByLabel('Name').fill(name);
  }
}

module.exports = Greeting;
module.exports.polite = (name) => `Hello ${name}`;
