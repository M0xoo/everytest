/** Says that it prints, so that `playwright merge-reports` does not tell what it reads. */
export default class Silence {
  printsToStdio() {
    return true;
  }
}
