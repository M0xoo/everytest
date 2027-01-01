import { AppRouterContext } from 'next/dist/shared/lib/app-router-context.shared-runtime';
import { RouterContext } from 'next/dist/shared/lib/router-context.shared-runtime';
import dynamic from 'next/dynamic';
import Head from 'next/head';
import Image from 'next/image';
import Link from 'next/link';
import { usePathname, useRouter } from 'next/navigation';
import { useRouter as usePagesRouter } from 'next/router';
import Script from 'next/script';
import { version } from 'react';
import Home from '@/app/page';
import { Counter } from '@/parts/Counter';
import red from './red.svg';

const Words = dynamic(() => import('./Words'), { loading: () => <i>not yet</i> });
const html = (name: string) => cy.get('[data-cy-root]').then(($root) => note(name, $root.html()));
const colour = (selector: string) => cy.get(selector).then(($one) => note(selector, getComputedStyle($one[0]!).color));
const fails = () => void cy.on('fail', (error) => note('failure', `${error.name}: ${error.message}`.split('\n\n')[0]));

describe('a part of an app', () => {
  it('counts', () => {
    cy.mount(<Counter start={1} />);
    cy.get('button').click();
    cy.get('output').should('have.text', '2');
    html('html');
    colour('output');
  });
  it('fails', () => {
    fails();
    cy.mount(<Counter start={1} />);
    cy.get('output').should('have.text', '3');
  });
  it('is a page', () => {
    cy.mount(<Home />);
    html('html');
  });
  it('has the style of the whole app', () => {
    cy.mount(<h1>title</h1>);
    colour('h1');
    cy.get('body').then(($body) => note('global', getComputedStyle($body[0]!).getPropertyValue('--global')));
  });
  it('has a style in its code', () => {
    cy.mount(<div><b>styled</b><style jsx>{'b { color: rgb(7, 8, 9); }'}</style></div>);
    colour('b');
    html('html');
  });
  it('is loaded later', () => {
    cy.mount(<Words />);
    cy.get('em');
    html('html');
  });
});

describe('what Next.js gives', () => {
  it('words of the config and of .env', () => {
    note('words', [process.env.OF_THE_CONFIG, process.env.PHASE, process.env.NEXT_PUBLIC_OPEN, process.env.NEXT_PUBLIC_KIND, process.env.KEPT_BACK, process.env.NODE_ENV]);
    note('built', __BUILT__);
    note('react', version);
  });
  it('a picture of the code', () => {
    note('red', red);
    cy.mount(<Image src={red} alt="red" />);
    html('html');
    cy.wait(200);
    cy.get('img').then(($one) => note('width', ($one[0] as HTMLImageElement).naturalWidth));
    cy.request({ url: red.src, failOnStatusCode: false }).then(({ status }) => note('status', status));
  });
  it('a picture of the public folder', () => {
    cy.mount(<Image src="/red.svg" alt="red" width={20} height={10} unoptimized />);
    html('html');
    cy.get('img').should(($one) => expect(($one[0] as HTMLImageElement).complete).to.equal(true)).then(($one) => note('width', ($one[0] as HTMLImageElement).naturalWidth));
  });
  it('a picture made smaller', () => {
    cy.mount(<Image src="/red.png" alt="red" width={20} height={10} />);
    html('html');
  });
  it('a link', () => {
    cy.mount(<Link href="/other">other</Link>);
    html('html');
  });
  it('a head and a script', () => {
    cy.mount(<><Head><title>mine</title></Head><Script id="one">{'window.ran = true'}</Script><b>there</b></>);
    html('html');
    cy.title().then((title) => note('title', title));
  });
});

describe('the router', () => {
  const Here = () => { const router = useRouter(); return <button onClick={() => router.push('/next')}>{usePathname() ?? 'nowhere'}</button>; };
  const There = () => { const router = usePagesRouter(); return <button onClick={() => router.push('/next')}>{router.pathname}</button>; };

  it('of an app is missing', () => {
    fails();
    cy.mount(<Here />);
  });
  it('of pages is missing', () => {
    fails();
    cy.mount(<There />);
  });
  it('of an app is given', () => {
    const push = cy.stub().as('push');
    cy.mount(<AppRouterContext.Provider value={{ push } as never}><Here /></AppRouterContext.Provider>);
    cy.get('button').click();
    cy.get('@push').should('have.been.calledOnceWith', '/next');
    html('html');
  });
  it('of pages is given', () => {
    const push = cy.stub().as('push');
    cy.mount(<RouterContext.Provider value={{ push, pathname: '/here' } as never}><There /></RouterContext.Provider>);
    cy.get('button').click();
    cy.get('@push').should('have.been.calledOnceWith', '/next');
    html('html');
  });
});
