import { useEffect, useState } from 'react';
import './counter.css';
import styles from './counter.module.css';

export const Counter = ({ name = 'counter', start = 0, onCount }) => {
  const [count, setCount] = useState(start);
  useEffect(() => {
    window.order.push(`${name} is there`);
    return () => window.order.push(`${name} is gone`);
  }, [name]);
  const add = () => {
    setCount(count + 1);
    onCount?.(count + 1);
  };
  return (
    <div className="counter">
      <button className={styles.add} onClick={add}>add</button>
      <output>{count}</output>
      <label>Name <input defaultValue={name} onChange={({ target }) => window.order.push(`typed ${target.value}`)} /></label>
    </div>
  );
};

export const Broken = () => {
  throw new Error('the component broke');
};

export const BrokenLater = () => {
  useEffect(() => {
    setTimeout(() => { throw new Error('broke behind the component'); }, 20);
  }, []);
  return <p>fine so far</p>;
};
