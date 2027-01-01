'use client';
import { useState } from 'react';
import styles from './counter.module.css';

export const Counter = ({ start }: { start: number }) => {
  const [count, setCount] = useState(start);
  return <p className={styles.counter}><button onClick={() => setCount(count + 1)}>add</button><output className={styles.count}>{count}</output></p>;
};
