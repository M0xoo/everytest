import { useState } from 'react';
import './App.css';
import styles from './App.module.css';
import address, { ReactComponent as Logo } from './logo.svg';

export const App = ({ start = 0 }) => {
  const [count, setCount] = useState(start);
  return (
    <div className="app">
      <Logo className="inline" />
      <img src={address} alt="logo" />
      <button className={styles.add} onClick={() => setCount(count + 1)}>add</button>
      <output>{count}</output>
      <p>{process.env.REACT_APP_NAME}</p>
    </div>
  );
};
