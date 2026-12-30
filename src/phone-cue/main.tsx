import React from 'react';
import ReactDOM from 'react-dom/client';
// The app's own styles: the page shows the companion's card as the app
// draws it, then adds what a phone needs under its own class.
import '../styles.css';
import { PhoneCuePage } from './PhoneCuePage';
import './phone-cue.css';

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <PhoneCuePage />
  </React.StrictMode>,
);
