import { createRoot } from 'react-dom/client';
import './index.css';
import App from './App';
import { connect } from './api';

connect();
createRoot(document.getElementById('root')!).render(<App />);
